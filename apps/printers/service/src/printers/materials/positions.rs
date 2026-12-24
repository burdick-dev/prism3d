//! Translate saved Machines reports into the current and retained views.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

use prism3d_contracts::machines::materials_v1::{
    ActivePrint, Availability, CurrentMachine, FdmHolder, HolderKind, HolderPresence, LoadedSlot,
    ReportedSlot, SlotReport,
};
use prism3d_contracts::machines::{AmsSerial, ReportedTag};
use sea_query::{Expr, ExprTrait, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::types::chrono::{DateTime, Utc};
use sqlx::{AssertSqlSafe, PgConnection, PgPool};
use uuid::Uuid;

use super::feed::{Location, Presence};

#[derive(sqlx::FromRow)]
pub(super) struct MachineRow {
    pub id: Uuid,
    pub name: String,
    pub model: Option<String>,
    pub status: Option<String>,
    pub job_state: Option<String>,
}

impl MachineRow {
    pub(super) const COLUMNS: [&str; 5] = ["id", "name", "model", "status", "job_state"];

    pub fn availability(&self) -> Availability {
        match self.status.as_deref() {
            None => Availability::Unknown,
            Some("unavailable") => Availability::Offline,
            Some(_) => Availability::Online,
        }
    }

    fn active_print(&self) -> Option<ActivePrint> {
        match (self.availability(), self.job_state.as_deref()) {
            (Availability::Online, Some("printing")) => Some(ActivePrint::Printing),
            (Availability::Online, Some("paused")) => Some(ActivePrint::Paused),
            _ => None,
        }
    }
}

#[derive(sqlx::FromRow)]
pub(in crate::printers) struct SlotRow {
    pub printer_id: Uuid,
    pub holder: String,
    pub unit_id: Option<i32>,
    pub unit_serial: Option<String>,
    unit_model: Option<String>,
    label: Option<String>,
    pub position: i32,
    pub attached: bool,
    #[sqlx(flatten)]
    report_state: ReportState,
    material: Option<String>,
    color: Option<String>,
    brand: Option<String>,
    product: Option<String>,
    #[sqlx(flatten)]
    identity: TagEvidence,
    note: Option<String>,
    remaining: Option<f64>,
    seen_at: DateTime<Utc>,
    pub placement_revision: Uuid,
    pub topology_revision: Uuid,
    pub ambiguous_holder: bool,
    pub occupancy_recorded: bool,
}

#[derive(sqlx::FromRow)]
struct ReportState {
    loaded: bool,
    unreported: bool,
    report_lost: bool,
}

#[derive(sqlx::FromRow)]
struct TagEvidence {
    tag_kind: Option<String>,
    tag: Option<String>,
    ambiguous_tag: bool,
}

pub(in crate::printers) async fn slot_rows(
    db: &mut PgConnection,
    printer: Option<Uuid>,
) -> sqlx::Result<Vec<SlotRow>> {
    let (sql, args) = Query::select()
        .columns([
            "printer_id",
            "holder",
            "unit_id",
            "unit_serial",
            "unit_model",
            "label",
            "position",
            "attached",
            "loaded",
            "unreported",
            "material",
            "color",
            "brand",
            "product",
            "tag_kind",
            "tag",
            "note",
            "remaining",
            "seen_at",
            "placement_revision",
            "topology_revision",
            "ambiguous_tag",
            "ambiguous_holder",
            "occupancy_recorded",
            "report_lost",
        ])
        .from("printer_positions")
        .and_where_option(printer.map(|printer| Expr::col("printer_id").eq(printer)))
        .order_by_columns([
            ("printer_id", Order::Asc),
            ("holder", Order::Asc),
            ("position", Order::Asc),
        ])
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await
}

impl SlotRow {
    fn tag(&self) -> Option<(String, String)> {
        if self.identity.ambiguous_tag || self.ambiguous_holder {
            return None;
        }
        let tag = self.identity.tag.as_deref()?.trim();
        let kind = self.identity.tag_kind.as_deref()?.trim();
        (!tag.is_empty() && !kind.is_empty()).then(|| (kind.to_owned(), tag.to_ascii_uppercase()))
    }

    pub fn presence(&self) -> Presence {
        if !self.attached {
            Presence::Detached
        } else if self.report_state.unreported
            || self.ambiguous_holder
            || self.report_state.report_lost
            || self.note.as_deref() == Some("may_be_on_external_holder")
        {
            Presence::Unreported
        } else if self.report_state.loaded {
            Presence::Loaded(self.tag())
        } else {
            Presence::Empty
        }
    }

    pub(super) fn location(&self) -> Location {
        Location {
            machine: self.printer_id,
            holder: self.holder.clone(),
            serial: self.unit_serial.clone(),
            slot: self.position,
        }
    }

    pub(super) fn key(&self) -> (Uuid, &str, i32) {
        (self.printer_id, &self.holder, self.position)
    }

    pub(super) fn same_evidence(&self, other: &Self, presence: &Presence) -> bool {
        self.occupancy_recorded == other.occupancy_recorded
            && self.location() == other.location()
            && &self.presence() == presence
            && (!matches!(presence, Presence::Loaded(None))
                || (self.material == other.material && self.color == other.color))
    }

    fn report(&self, online: bool) -> SlotReport {
        // Detached units keep what they last reported for display.
        if self.report_state.unreported
            || self.ambiguous_holder
            || (online && self.attached && self.report_state.report_lost)
        {
            return SlotReport::Unreported;
        }
        let observed_at = self.seen_at;
        if self.report_state.loaded {
            SlotReport::Loaded {
                observed_at,
                details: LoadedSlot {
                    tag: self.tag().map(|(kind, value)| ReportedTag { kind, value }),
                    material: self.material.clone(),
                    brand: self.brand.clone(),
                    product: self.product.clone(),
                    rgb: self.color.as_deref().and_then(rgb),
                    remaining: self.remaining.and_then(|value| value.try_into().ok()),
                },
            }
        } else {
            SlotReport::Empty { observed_at }
        }
    }
}

fn rgb(value: &str) -> Option<[u8; 3]> {
    let value = value.trim_start_matches('#');
    let channel = |n| u8::from_str_radix(value.get(n..n + 2)?, 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

pub(super) const FALLBACK: &str = "external";

fn serial(value: Option<&str>) -> sqlx::Result<Option<AmsSerial>> {
    value
        .map(|v| v.try_into().map_err(sqlx::Error::protocol))
        .transpose()
}

fn holder(rows: &[&SlotRow], online: bool) -> sqlx::Result<FdmHolder> {
    let first = rows
        .first()
        .ok_or_else(|| sqlx::Error::protocol("missing machine holder"))?;
    let kind = if let Some(port) = first.unit_id {
        let port = u32::try_from(port).map_err(sqlx::Error::protocol)?;
        let positions = rows
            .iter()
            .map(|row| row.position)
            .max()
            .and_then(number)
            .ok_or_else(|| sqlx::Error::protocol("invalid machine holder slot count"))?;
        HolderKind::Ams {
            port: port.into(),
            serial: serial(first.unit_serial.as_deref())?,
            model: first.unit_model.clone(),
            positions,
        }
    } else {
        HolderKind::External {
            label: first.label.clone(),
        }
    };
    let slots = rows
        .iter()
        .map(|row| {
            Ok(ReportedSlot {
                position: number(row.position)
                    .ok_or_else(|| sqlx::Error::protocol("invalid slot"))?,
                note: row.note.clone(),
                report: row.report(online),
            })
        })
        .collect::<sqlx::Result<_>>()?;
    Ok(FdmHolder {
        key: first
            .holder
            .as_str()
            .try_into()
            .map_err(sqlx::Error::protocol)?,
        kind,
        presence: if first.attached {
            HolderPresence::Attached
        } else {
            HolderPresence::Detached
        },
        slots,
    })
}

fn number(value: i32) -> Option<NonZeroU32> {
    u32::try_from(value).ok().and_then(NonZeroU32::new)
}

fn holders(rows: &[SlotRow], online: bool) -> sqlx::Result<Vec<FdmHolder>> {
    // A reused port can retain detached rows of a previously mounted unit.
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    let mut attached = BTreeSet::new();
    for row in rows {
        let key = (&row.holder, &row.unit_serial, row.attached);
        if row.attached {
            attached.insert(key.0);
        }
        groups.entry(key).or_default().push(row);
    }
    let mut holders = groups
        .values()
        .map(|group| holder(group, online))
        .collect::<sqlx::Result<Vec<_>>>()?;
    if attached.is_empty() {
        holders.push(FdmHolder {
            key: FALLBACK.try_into().map_err(sqlx::Error::protocol)?,
            kind: HolderKind::External {
                label: Some("External".into()),
            },
            presence: HolderPresence::AssumedExternal,
            slots: vec![ReportedSlot {
                position: NonZeroU32::MIN,
                note: None,
                report: SlotReport::Unreported,
            }],
        });
    }
    Ok(holders)
}

pub(super) async fn current(pool: &PgPool) -> sqlx::Result<Vec<CurrentMachine>> {
    let mut tx = super::read_snapshot(pool).await?;
    let (sql, args) = Query::select()
        .columns(MachineRow::COLUMNS)
        .from("printers")
        .order_by("id", Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    let machines: Vec<MachineRow> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(&mut *tx)
        .await?;
    let rows = slot_rows(&mut tx, None).await?;
    let mut grouped = rows
        .as_slice()
        .chunk_by(|a, b| a.printer_id == b.printer_id)
        .peekable();
    let result = machines
        .into_iter()
        .map(|machine| {
            let rows = if grouped
                .peek()
                .and_then(|rows| rows.first())
                .is_some_and(|row| row.printer_id == machine.id)
            {
                grouped.next().unwrap_or_default()
            } else {
                &[]
            };
            let availability = machine.availability();
            Ok(CurrentMachine {
                id: machine.id.into(),
                availability,
                active_print: machine.active_print(),
                name: machine.name,
                model: machine.model,
                holders: holders(rows, availability == Availability::Online)?,
            })
        })
        .collect();
    tx.commit().await?;
    result
}
