use prism3d_contracts::host::configuration_v1::SourceId;
use sea_query::{
    Expr, ExprTrait, Func, JoinType, LockType, OnConflict, Order, PostgresQueryBuilder, Query,
    extension::postgres::PgBinOper,
};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgPool, postgres::PgQueryResult};
use uuid::Uuid;

use super::{Binding, Device};
use crate::{Failure, Mode};

pub(super) const BINDINGS: &str = "place_climate_bindings";
const EDITABLE: [&str; 6] = [
    "device_name",
    "humidity",
    "temperature",
    "power",
    "energy",
    "revision",
];

pub(super) enum Visibility {
    All,
    Release(SourceId),
}

pub(super) async fn list(pool: &PgPool, visibility: Visibility) -> sqlx::Result<Vec<Binding>> {
    // Only admins need to see dormant bindings so they can unlink them.
    let source = match visibility {
        Visibility::All => None,
        Visibility::Release(source) => Some(Uuid::from(source)),
    };
    let (sql, args) = Query::select()
        .columns(["place_id", "device_id", "source", "source_id"].map(|column| ("b", column)))
        .columns(EDITABLE.map(|column| ("b", column)))
        .expr_as(Expr::col(("p", "code")), "place")
        .from_as(BINDINGS, "b")
        .join_as(
            JoinType::InnerJoin,
            "places",
            "p",
            Expr::col(("p", "id")).equals(("b", "place_id")),
        )
        .and_where_option(source.map(|id| Expr::col(("b", "source_id")).eq(id)))
        .order_by(("p", "code"), Order::Asc)
        .order_by(("b", "device_id"), Order::Asc)
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_all(pool)
        .await
}

async fn check_assignment(
    change: &mut PgConnection,
    mode: Mode,
    binding: &Binding,
) -> Result<(), Failure> {
    // Serialize assignments at this place so two devices can't claim the same entity
    // under different roles. The partial unique indexes protect the roles themselves.
    let (sql, args) = Query::select()
        .column("kind")
        .from("places")
        .and_where(Expr::col("id").eq(binding.place_id))
        .lock(LockType::NoKeyUpdate)
        .build_sqlx(PostgresQueryBuilder);
    let kind: Option<String> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *change)
        .await?;
    let device = &binding.device;
    let kind = kind.ok_or_else(crate::places::no_place)?;
    device.entities.validate_place(mode, &kind)?;

    let claimed = Query::select()
        .expr(Expr::cust("1"))
        .from(BINDINGS)
        .and_where(Expr::col("place_id").eq(binding.place_id))
        .and_where(Expr::col("device_id").ne(device.device_id.as_str()))
        .and_where(Expr::col("source_id").eq(device.source_id))
        .and_where(
            Expr::cust("ARRAY[humidity, temperature, power, energy]").binary(
                PgBinOper::Overlap,
                device
                    .entities
                    .ids()
                    .into_iter()
                    .map(str::to_owned)
                    .collect::<Vec<_>>(),
            ),
        )
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::exists(claimed))
        .build_sqlx(PostgresQueryBuilder);
    let claimed: bool = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(change)
        .await?;
    if claimed {
        return Err(Failure::Conflict(
            "This sensor is already linked to this place.".into(),
        ));
    }
    Ok(())
}

pub(super) async fn save(
    change: &mut PgConnection,
    mode: Mode,
    binding: &Binding,
    expected_revision: Option<Uuid>,
) -> Result<(), Failure> {
    check_assignment(change, mode, binding).await?;
    // An edit may update an existing revision, but must never recreate a removed binding.
    let result = match expected_revision {
        Some(revision) => update(change, binding, revision).await,
        None => upsert(change, binding).await,
    }
    .map_err(|error| {
        if error
            .as_database_error()
            .is_some_and(|db| db.is_unique_violation())
        {
            Failure::Conflict("Another device already supplies this reading at this place.".into())
        } else {
            Failure::Database(error)
        }
    })?;
    if result.rows_affected() == 0 {
        let reason = if expected_revision.is_some() {
            "This sensor binding changed. Open it again to review the current assignments."
        } else {
            "This device is linked to a different source. Unlink it first."
        };
        return Err(Failure::Conflict(reason.into()));
    }
    Ok(())
}

fn editable(device: &Device, revision: Uuid) -> [Expr; EDITABLE.len()] {
    [
        device.device_name.as_str().into(),
        device.entities.humidity.as_deref().into(),
        device.entities.temperature.as_deref().into(),
        device.entities.power.as_deref().into(),
        device.entities.energy.as_deref().into(),
        revision.into(),
    ]
}

async fn update(
    change: &mut PgConnection,
    binding: &Binding,
    revision: Uuid,
) -> sqlx::Result<PgQueryResult> {
    let device = &binding.device;
    let (sql, args) = Query::update()
        .table(BINDINGS)
        .values(EDITABLE.into_iter().zip(editable(device, binding.revision)))
        .and_where(Expr::col("place_id").eq(binding.place_id))
        .and_where(Expr::col("device_id").eq(device.device_id.as_str()))
        .and_where(Expr::col("source").eq(device.source.as_str()))
        .and_where(Expr::col("source_id").eq(device.source_id))
        .and_where(Expr::col("revision").eq(revision))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(change)
        .await
}

async fn upsert(change: &mut PgConnection, binding: &Binding) -> sqlx::Result<PgQueryResult> {
    let device = &binding.device;
    let key: [Expr; 4] = [
        binding.place_id.into(),
        device.device_id.as_str().into(),
        device.source.as_str().into(),
        device.source_id.into(),
    ];
    let (sql, args) = Query::insert()
        .into_table(BINDINGS)
        .columns(
            ["place_id", "device_id", "source", "source_id"]
                .into_iter()
                .chain(EDITABLE),
        )
        .values_panic(key.into_iter().chain(editable(device, binding.revision)))
        .on_conflict(
            OnConflict::columns(["place_id", "device_id"])
                .update_columns(EDITABLE)
                .action_and_where(Expr::col((BINDINGS, "source")).equals(("excluded", "source")))
                .action_and_where(
                    Expr::col((BINDINGS, "source_id")).equals(("excluded", "source_id")),
                )
                .to_owned(),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(change)
        .await
}

/// Returns false when a different revision remains at this place.
pub(super) async fn remove(
    change: &mut PgConnection,
    place_id: Uuid,
    revision: Uuid,
) -> sqlx::Result<bool> {
    let (sql, args) = Query::delete()
        .from_table(BINDINGS)
        .and_where(Expr::col("place_id").eq(place_id))
        .and_where(Expr::col("revision").eq(revision))
        .build_sqlx(PostgresQueryBuilder);
    let removed = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *change)
        .await?;
    if removed.rows_affected() > 0 {
        return Ok(true);
    }
    // A no-op is idempotent only if there is no binding left. Never delete after this read.
    let bound = Query::select()
        .expr(Expr::cust("1"))
        .from(BINDINGS)
        .and_where(Expr::col("place_id").eq(place_id))
        .take();
    let (sql, args) = Query::select()
        .expr(Expr::not_exists(bound))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(change)
        .await
}

/// Postgres delivers this existing browser notice only if the binding commits.
pub(super) async fn notify_place_changed(tx: &mut PgConnection, code: &str) -> sqlx::Result<()> {
    let (sql, args) = Query::select()
        .expr(Func::cust("pg_notify").args([
            Expr::val(crate::changes::CHANNEL),
            Expr::val(format!("places:{code}")),
        ]))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(tx)
        .await?;
    Ok(())
}
