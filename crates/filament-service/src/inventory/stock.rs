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
use sqlx::{PgExecutor, types::Json};
use uuid::Uuid;

use super::Owner;
use crate::{
    Failure,
    details::{Stored, stored},
    history::{self, Change},
    machines::{active_place, commit_placement},
    moving, print_usage,
};

impl SlotStockReader for Owner {
    fn resolve_slot<'a>(
        &'a self,
        caller: &'a Caller,
        slot: &'a PlacementTarget,
    ) -> Pin<Box<dyn Future<Output = Result<SlotStock, StockReadError>> + Send + 'a>> {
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
    ) -> Pin<Box<dyn Future<Output = Result<Vec<StockSpool>, StockReadError>> + Send + 'a>> {
        Box::pin(async move {
            self.stock_access
                .as_ref()
                .ok_or(StockReadError::Forbidden)?
                .authorize(grant)?;
            Ok(stock_rows(&self.pool, None)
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
        let snapshot = machines
            .current()
            .await
            .map_err(|_| StockReadError::Unavailable)?;
        let Some((kind, reported)) = current_target(&snapshot, target) else {
            return Ok(result);
        };
        let mut tx = self.pool.begin().await.map_err(unavailable)?;
        sqlx::query("set transaction isolation level repeatable read, read only")
            .execute(&mut *tx)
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
            result.placed = stock_rows(&mut *tx, Some((place, position))).await?;
        }
        if let Some(reported) = reported {
            result.tagged = tagged_stock(&mut *tx, reported).await?;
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
            remaining: print_usage::mass(self.weight).map_err(|_| StockReadError::Unavailable)?,
            placement: self.place_id.map(|id| Placement {
                place: id.into(),
                spot,
            }),
        })
    }
}

macro_rules! spool_query {
    ($where:literal) => {
        concat!("select s.id, ", stored!(), " as details, s.catalog_id::text as catalog_color,
            s.remaining_weight_grams as weight, s.place_id, s.position, s.spot_column, s.spot_row
            from spools s ", $where,
            " and s.archived_at is null and s.removed_at is null and not s.on_order order by s.number")
    };
}

async fn stock_rows(
    db: impl PgExecutor<'_>,
    slot: Option<(Uuid, Option<i32>)>,
) -> Result<Vec<StockSpool>, StockReadError> {
    let rows: Vec<Row> = sqlx::query_as(spool_query!(
        "where ($1::uuid is null or s.place_id = $1 and s.position is not distinct from $2)"
    ))
    .bind(slot.map(|(place, _)| place))
    .bind(slot.and_then(|(_, slot)| slot))
    .fetch_all(db)
    .await
    .map_err(unavailable)?;
    rows.into_iter().map(Row::stock).collect()
}

async fn tagged_stock(
    db: impl PgExecutor<'_>,
    report: &LoadedSlot,
) -> Result<Option<StockSpool>, StockReadError> {
    let Some(tag) = &report.tag else {
        return Ok(None);
    };
    sqlx::query_as(spool_query!(
        "join spool_tags t on t.spool_id = s.id where t.released_at is null and t.kind = $1 and t.value = $2"
    ))
    .bind(&tag.kind).bind(tag.value.trim().to_ascii_uppercase()).fetch_optional(db)
    .await.map_err(unavailable)?.map(Row::stock).transpose()
}

impl MachinePlacementWriter for Owner {
    fn confirm_placement<'a>(
        &'a self,
        caller: &'a Caller,
        command: &'a ConfirmPlacement<'a>,
    ) -> Pin<Box<dyn Future<Output = Result<PlacementResult, PlacementError>> + Send + 'a>> {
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
            match result {
                Ok(result) => {
                    commit_placement(tx, hold).await?;
                    Ok(result)
                }
                Err(error) => {
                    tx.rollback().await.map_err(write_error)?;
                    drop(hold);
                    Err(error)
                }
            }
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
    crate::displace::lock(tx, id).await.map_err(write_error)?;
    let actual = active_place(&mut **tx, target.machine, &target.position)
        .await
        .map_err(write_error)?;
    if actual != Some(id) {
        return Err(PlacementError::Changed);
    }
    let (code, kind): (String, String) =
        sqlx::query_as("select code, kind from places where id = $1 for share")
            .bind(id)
            .fetch_one(&mut **tx)
            .await
            .map_err(write_error)?;
    let (spot, position) = if kind == "ams" {
        (
            Spot::Ams(target.position.slot),
            Some(crate::printer_places::number(target.position.slot.get()).map_err(write_error)?),
        )
    } else {
        (Spot::Unnumbered, None)
    };
    let placed = Placement {
        place: id.into(),
        spot,
    };
    let occupants = lock_occupants(tx, id, position).await?;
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

async fn lock_occupants(
    tx: &mut Change<'_>,
    place: Uuid,
    position: Option<i32>,
) -> Result<Vec<SpoolId>, PlacementError> {
    let found: Vec<Uuid> = sqlx::query_scalar(
        "select id from spools where place_id = $1 and position is not distinct from $2
         and archived_at is null and removed_at is null and not on_order order by number for update",
    ).bind(place).bind(position).fetch_all(&mut **tx).await.map_err(write_error)?;
    Ok(found.into_iter().map(Into::into).collect())
}

async fn eligible(
    tx: &mut Change<'_>,
    spool: Uuid,
    intent: &PlacementIntent,
) -> Result<String, PlacementError> {
    let row: Option<(String, Option<Uuid>)> = sqlx::query_as(
        "select code, place_id from spools where id = $1 and archived_at is null
         and not on_order and removed_at is null for update",
    )
    .bind(spool)
    .fetch_optional(&mut **tx)
    .await
    .map_err(write_error)?;
    let (code, place) = row.ok_or(PlacementError::Missing)?;
    match intent {
        PlacementIntent::TransferFrom(expected) if place != Some(Uuid::from(*expected)) => {
            return Err(PlacementError::Changed);
        }
        PlacementIntent::LinkTag(tag) => {
            let linked: bool = sqlx::query_scalar(
                "select exists(select from spool_tags where released_at is null and spool_id = $1 and kind <> 'nfc')",
            ).bind(spool).fetch_one(&mut **tx).await.map_err(write_error)?;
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

fn unavailable(error: sqlx::Error) -> StockReadError {
    tracing::warn!(%error, "Filament could not read its stock");
    StockReadError::Unavailable
}

fn write_error(error: sqlx::Error) -> PlacementError {
    tracing::warn!(%error, "Filament could not commit inventory placement");
    PlacementError::Unavailable
}

fn placement_failure(error: Failure) -> PlacementError {
    match error {
        Failure::Database(error) => write_error(error),
        Failure::NotFound(_) => PlacementError::Missing,
        Failure::Conflict(_) => PlacementError::Changed,
        _ => PlacementError::Refused,
    }
}
