use std::{future::Future, num::NonZeroU32, pin::Pin};

use filament::place::Destination;
use prism3d_contracts::{
    filament::stock_v1::{
        CatalogMatch, ConfirmPlacement, MachinePlacementWriter, Placement, PlacementError,
        PlacementIntent, PlacementResult, SlotStock, SlotStockReader, SpoolId, Spot, StockMatch,
        StockMatchGrant, StockMatcher, StockReadError, StockSpool,
    },
    host::identity_v1::{Action, AdmissionTarget, Caller},
    machines::{
        materials_v1::{CurrentMachine, HolderKind, HolderPresence, LoadedSlot, SlotReport},
        readiness_v1::PlacementTarget,
    },
};
use rust_decimal::Decimal;
use sqlx::types::Json;
use uuid::Uuid;

use super::{
    Owner,
    stock_errors::{placement_failure, unavailable, write_error},
};
use crate::{
    details::Stored,
    history::{self, Change},
    machines::{active_place, commit_placement, lock_destination, rollback_placement},
    moving, print_usage,
};

type Answer<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

mod store;

impl SlotStockReader for Owner {
    fn resolve_slot<'a>(
        &'a self,
        caller: &'a Caller,
        slot: &'a PlacementTarget,
    ) -> Answer<'a, SlotStock, StockReadError> {
        Box::pin(async move {
            self.identity
                .admit(caller, AdmissionTarget::Inventory)
                .await?;
            self.current_slot(slot).await
        })
    }
}

impl StockMatcher for Owner {
    fn match_stock<'a>(
        &'a self,
        grant: &'a StockMatchGrant,
        query: &'a StockMatch,
    ) -> Answer<'a, Vec<StockSpool>, StockReadError> {
        Box::pin(async move {
            self.stock_access
                .as_ref()
                .ok_or(StockReadError::Forbidden)?
                .authorize(grant)?;
            Ok(store::stock_rows(&self.pool, None)
                .await?
                .into_iter()
                .filter(|spool| query.matches(spool))
                .collect())
        })
    }
}

impl Owner {
    async fn current_slot(&self, target: &PlacementTarget) -> Result<SlotStock, StockReadError> {
        let mut result = SlotStock {
            place: None,
            tagged: None,
            placed: Vec::new(),
            catalog_match: None,
        };
        let Some(machines) = &self.machines else {
            return Ok(result);
        };
        let snapshot = machines.current().await.map_err(unavailable)?;
        let Some((kind, reported)) = current_target(&snapshot, target) else {
            return Ok(result);
        };
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        crate::database::read_snapshot(&mut tx)
            .await
            .map_err(unavailable)?;
        let rel = active_place(&mut *tx, target.machine, &target.position)
            .await
            .map_err(unavailable)?;
        if let Some(place) = rel {
            let spot = match kind {
                HolderKind::Ams { .. } => Spot::Ams(target.position.slot),
                HolderKind::External { .. } => Spot::Unnumbered,
            };
            let position = match spot {
                Spot::Ams(slot) => {
                    Some(crate::printer_places::number(slot.get()).map_err(unavailable)?)
                }
                _ => None,
            };
            result.place = Some(Placement {
                place: place.into(),
                spot,
            });
            result.placed = store::stock_rows(&mut *tx, Some((place, position))).await?;
        }
        if let Some(reported) = reported {
            result.tagged = store::tagged_stock(&mut *tx, reported).await?;
            result.catalog_match = self.catalog_match(reported)?;
        }
        tx.commit().await.map_err(unavailable)?;
        Ok(result)
    }

    fn catalog_match(&self, report: &LoadedSlot) -> Result<Option<CatalogMatch>, StockReadError> {
        let (Some(brand), Some(product), Some([r, g, b])) =
            (&report.brand, &report.product, report.rgb)
        else {
            return Ok(None);
        };
        let hex = format!("#{r:02X}{g:02X}{b:02X}");
        Ok(self
            .catalog
            .slot_color(brand, product, &hex)
            .map_err(|error| {
                tracing::warn!(%error, "unable to match machine slot catalog description");
                StockReadError::Unavailable
            })?
            .map(|entry| CatalogMatch {
                filament: prism3d_contracts::filament::stock_v1::FilamentId(entry.filament.id),
                color: prism3d_contracts::filament::stock_v1::ColorId(entry.color.id),
            }))
    }
}

fn current_target<'a>(
    snapshot: &'a [CurrentMachine],
    target: &PlacementTarget,
) -> Option<(&'a HolderKind, Option<&'a LoadedSlot>)> {
    let machine = snapshot
        .iter()
        .find(|machine| machine.id == target.machine)?;
    let holder = machine.holders.iter().find(|holder| {
        holder.key == target.position.holder && holder.presence != HolderPresence::Detached
    })?;
    let serial = match &holder.kind {
        HolderKind::Ams { serial, .. } => serial.as_ref(),
        HolderKind::External { .. } => None,
    };
    if serial != target.position.unit_serial.as_ref() {
        return None;
    }
    let slot = holder
        .slots
        .iter()
        .find(|slot| slot.position == target.position.slot)?;
    let reported = match &slot.report {
        SlotReport::Loaded { details, .. } => Some(details),
        _ => None,
    };
    Some((&holder.kind, reported))
}

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    details: Json<Stored>,
    catalog_color: Option<String>,
    weight: Decimal,
    place_id: Option<Uuid>,
    position: Option<i32>,
    spot_column: Option<i32>,
    spot_row: Option<i32>,
}

impl Row {
    fn stock(self) -> Result<StockSpool, StockReadError> {
        let index = |value| u32::try_from(value).ok().and_then(NonZeroU32::new);
        let spot = if let Some(slot) = self.position.and_then(index) {
            Spot::Ams(slot)
        } else if let (Some(column), Some(row)) = (
            self.spot_column.and_then(index),
            self.spot_row.and_then(index),
        ) {
            Spot::Storage { column, row }
        } else {
            Spot::Unnumbered
        };
        Ok(StockSpool {
            spool: self.id.into(),
            material: self.details.0.entry().map(|entry| entry.filament.material),
            catalog_color: self
                .catalog_color
                .map(prism3d_contracts::filament::stock_v1::ColorId),
            remaining: print_usage::mass(self.weight).map_err(unavailable)?,
            placement: self.place_id.map(|id| Placement {
                place: id.into(),
                spot,
            }),
        })
    }
}

impl MachinePlacementWriter for Owner {
    fn confirm_placement<'a>(
        &'a self,
        caller: &'a Caller,
        command: &'a ConfirmPlacement<'a>,
    ) -> Answer<'a, PlacementResult, PlacementError> {
        Box::pin(async move {
            let target = &command.reviewed.snapshot().target;
            self.identity
                .authorize(caller, Action::MaintainInventory)
                .await?;
            self.identity
                .authorize(
                    caller,
                    Action::Assign {
                        machine: target.machine,
                    },
                )
                .await?;
            let machines = self.machines.as_ref().ok_or(PlacementError::Unavailable)?;
            let hold = machines
                .hold(
                    caller,
                    target,
                    command.reviewed,
                    command.intent.requirement(),
                )
                .await?;
            let mut tx = self.pool.begin().await.map_err(write_error)?;
            let result = place(&mut tx, command).await;
            if result.is_ok() {
                commit_placement(tx, hold).await?;
            } else {
                rollback_placement(tx, hold).await?;
            }
            result
        })
    }
}

async fn place(
    tx: &mut Change<'_>,
    command: &ConfirmPlacement<'_>,
) -> Result<PlacementResult, PlacementError> {
    let target = &command.reviewed.snapshot().target;
    let proposed = command.expected.destination;
    let id = Uuid::from(proposed.place);
    let position = match proposed.spot {
        Spot::Ams(slot) => Some(crate::printer_places::number(slot.get()).map_err(write_error)?),
        Spot::Unnumbered => None,
        Spot::Storage { .. } => return Err(PlacementError::Changed),
    };
    let occupants: Vec<SpoolId> = lock_destination(tx, target, id, position)
        .await
        .map_err(write_error)?
        .ok_or(PlacementError::Changed)?
        .into_iter()
        .map(Into::into)
        .collect();
    let (code, kind) = store::shared_place(tx, id).await.map_err(write_error)?;
    let spot = if kind == "ams" {
        Spot::Ams(target.position.slot)
    } else {
        Spot::Unnumbered
    };
    let placed = Placement {
        place: id.into(),
        spot,
    };
    command.expected.check(placed, &occupants)?;
    let from = Uuid::from(command.spool);
    let spool = eligible(tx, from, &command.intent).await?;
    moving::move_to(
        tx,
        &spool,
        &Destination {
            place: Some(code),
            position,
            ..Destination::default()
        },
    )
    .await
    .map_err(placement_failure)?;
    let displaced = occupants
        .into_iter()
        .filter(|spool| *spool != command.spool)
        .collect();
    Ok(PlacementResult { placed, displaced })
}

async fn eligible(
    tx: &mut Change<'_>,
    spool: Uuid,
    intent: &PlacementIntent,
) -> Result<String, PlacementError> {
    let (code, place) = store::eligible_spool(tx, spool)
        .await
        .map_err(crate::Failure::from)
        .and_then(|row| row.ok_or_else(history::no_spool))
        .map_err(placement_failure)?;
    match intent {
        PlacementIntent::TransferFrom(expected) if place != Some(Uuid::from(*expected)) => {
            return Err(PlacementError::Changed);
        }
        PlacementIntent::LinkTag(tag) => {
            let linked = store::has_rfid(tx, spool).await.map_err(write_error)?;
            if linked || tag.kind != "bambu_rfid" || tag.value.trim().is_empty() {
                return Err(PlacementError::Refused);
            }
            let value = tag.value.trim().to_ascii_uppercase();
            crate::tag_links::link_tag(tx, spool, &tag.kind, &value)
                .await
                .map_err(placement_failure)?;
            history::record(
                tx,
                spool,
                "tag_added",
                serde_json::json!({"kind": tag.kind, "value": value}),
            )
            .await
            .map_err(write_error)?;
        }
        _ => {}
    }
    Ok(code)
}
