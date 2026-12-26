//! A committed claim is never recaptured from a later catalog. Pin selection
//! is transactional; hashing the selected files never holds a database lock.
mod selection;

use prism3d_contracts::snapshots_v1::{ManagedVersion, SnapshotError, SnapshotKey};
use sea_query::{OnConflict, Order, UpdateStatement};

use super::{
    Expr, ExprTrait, PostgresQueryBuilder, Query, SqliteQueryBuilder, SqlxBinder, Store, Uuid,
};
use selection::insert_pin;

const SETS: &str = "storage_snapshot_sets";
const PINS: &str = "storage_snapshot_pins";

#[derive(Clone, Copy, PartialEq, Eq, sqlx::Type)]
#[repr(i16)]
pub(in crate::registry) enum State {
    Claimed = 0,
    Protected = 1,
    Ready = 2,
    Released = 3,
}

#[derive(Clone, Copy)]
pub(in crate::registry) struct Point {
    pub key: SnapshotKey,
    pub lineage: Uuid,
}

impl Point {
    fn matches(self) -> Expr {
        Expr::col("id")
            .eq(Uuid::from(self.key.id))
            .and(Expr::col("installation").eq(Uuid::from(self.key.history.installation)))
            .and(Expr::col("timeline").eq(Uuid::from(self.key.history.timeline)))
            .and(Expr::col("lineage").eq(self.lineage))
    }

    fn transition(self, state: State) -> UpdateStatement {
        Query::update()
            .table(SETS)
            .value("state", state as i16)
            .and_where(self.matches())
            .take()
    }
}

#[derive(sqlx::FromRow, PartialEq, Eq)]
pub(in crate::registry) struct Pin {
    pub owner_id: Uuid,
    pub object_id: Uuid,
    pub physical_id: Uuid,
    pub location_id: Uuid,
    pub bytes: i64,
    pub sha256: Vec<u8>,
    pub stamp: Vec<u8>,
}

const COLUMNS: [&str; 7] = [
    "owner_id",
    "object_id",
    "physical_id",
    "location_id",
    "bytes",
    "sha256",
    "stamp",
];

fn uncertain(error: sqlx::Error) -> SnapshotError {
    tracing::warn!(%error, "cannot confirm Storage snapshot journal");
    SnapshotError::Uncertain
}

// A pin protects the physical file, not whichever version serves new reads.
// Only explicit snapshot release deletes pins, in its tombstone transaction.
pub(super) fn unpinned(physical: Uuid) -> Expr {
    Expr::exists(
        Query::select()
            .column("snapshot_id")
            .from(PINS)
            .and_where(Expr::col("physical_id").eq(physical))
            .take(),
    )
    .not()
}

impl Store {
    pub(in crate::registry) async fn claim_snapshot(
        &self,
        point: Point,
        selection: &[u8; 32],
    ) -> Result<bool, SnapshotError> {
        let history = point.key.history;
        let insert = Query::insert()
            .into_table(SETS)
            .columns([
                "id",
                "installation",
                "timeline",
                "lineage",
                "selection",
                "state",
            ])
            .values_panic([
                Uuid::from(point.key.id).into(),
                Uuid::from(history.installation).into(),
                Uuid::from(history.timeline).into(),
                point.lineage.into(),
                selection.to_vec().into(),
                (State::Claimed as i16).into(),
            ])
            .on_conflict(OnConflict::column("id").do_nothing().to_owned())
            .take();
        with_pool!(self, insert, |pool, sql, args| {
            let result = sqlx::query_with(sql, args)
                .execute(pool)
                .await
                .map_err(uncertain)?;
            Ok(result.rows_affected() == 1)
        })
    }

    pub(in crate::registry) async fn snapshot_state(
        &self,
        point: Point,
        selection: Option<&[u8; 32]>,
    ) -> Result<State, SnapshotError> {
        let query = Query::select()
            .columns(["state", "selection"])
            .from(SETS)
            .and_where(point.matches())
            .take();
        with_pool!(self, query, |pool, sql, args| {
            let (state, saved): (State, Vec<u8>) = sqlx::query_as_with(sql, args)
                .fetch_optional(pool)
                .await
                .map_err(uncertain)?
                .ok_or(SnapshotError::Missing)?;
            if selection.is_some_and(|expected| saved != *expected) {
                return Err(SnapshotError::Conflict);
            }
            Ok(state)
        })
    }

    /// First take the set's writer lock, then lock the publications in
    /// canonical order. A concurrent release/switch wins or waits for all
    /// pins to be visible. No backend operations in this transaction.
    pub(in crate::registry) async fn protect(
        &self,
        point: Point,
        versions: &[ManagedVersion],
    ) -> Result<(), SnapshotError> {
        let mut update = point.transition(State::Protected);
        update.and_where(Expr::col("state").eq(State::Claimed as i16));
        with_pool!(self, update, |pool, sql, args, builder| {
            let mut tx = pool.begin().await.map_err(uncertain)?;
            let result = sqlx::query_with(sql, args)
                .execute(&mut *tx)
                .await
                .map_err(uncertain)?;
            if result.rows_affected() != 1 {
                return Err(SnapshotError::Uncertain);
            }
            for &version in versions {
                let insert = insert_pin(point.key, version)?;
                let (sql, args) = insert.build_sqlx(builder());
                let result = sqlx::query_with(sqlx::AssertSqlSafe(sql), args)
                    .execute(&mut *tx)
                    .await
                    .map_err(uncertain)?;
                if result.rows_affected() != 1 {
                    return Err(SnapshotError::Unverified);
                }
            }
            tx.commit().await.map_err(uncertain)
        })
    }

    pub(in crate::registry) async fn snapshot_pins(
        &self,
        point: Point,
    ) -> Result<Vec<Pin>, SnapshotError> {
        let query = Query::select()
            .columns(COLUMNS)
            .from(PINS)
            .and_where(Expr::col("snapshot_id").eq(Uuid::from(point.key.id)))
            .order_by("owner_id", Order::Asc)
            .order_by("object_id", Order::Asc)
            .take();
        with_pool!(self, query, |pool, sql, args| {
            sqlx::query_as_with(sql, args)
                .fetch_all(pool)
                .await
                .map_err(uncertain)
        })
    }

    pub(in crate::registry) async fn readable_pin(
        &self,
        point: Point,
        version: ManagedVersion,
    ) -> Result<Pin, SnapshotError> {
        let ready = Query::select()
            .column("id")
            .from(SETS)
            .and_where(point.matches())
            .and_where(Expr::col("state").eq(State::Ready as i16))
            .take();
        let query = Query::select()
            .columns(COLUMNS)
            .from(PINS)
            .and_where(Expr::col("snapshot_id").in_subquery(ready))
            .and_where(Expr::col("owner_id").eq(Uuid::from(version.owner)))
            .and_where(Expr::col("object_id").eq(Uuid::from(version.reference.object)))
            .take();
        with_pool!(self, query, |pool, sql, args| {
            sqlx::query_as_with(sql, args)
                .fetch_optional(pool)
                .await
                .map_err(uncertain)?
                .ok_or(SnapshotError::Missing)
        })
    }

    pub(in crate::registry) async fn ready_snapshot(
        &self,
        point: Point,
    ) -> Result<(), SnapshotError> {
        let mut update = point.transition(State::Ready);
        update.and_where(Expr::col("state").eq(State::Protected as i16));
        with_pool!(self, update, |pool, sql, args| {
            sqlx::query_with(sql, args)
                .execute(pool)
                .await
                .map_err(uncertain)?;
            Ok(())
        })
    }

    pub(in crate::registry) async fn release_snapshot(
        &self,
        point: Point,
    ) -> Result<(), SnapshotError> {
        let update = point.transition(State::Released);
        let delete = Query::delete()
            .from_table(PINS)
            .and_where(Expr::col("snapshot_id").eq(Uuid::from(point.key.id)))
            .take();
        with_pool!(self, update, |pool, sql, args, builder| {
            let mut tx = pool.begin().await.map_err(uncertain)?;
            let result = sqlx::query_with(sql, args)
                .execute(&mut *tx)
                .await
                .map_err(uncertain)?;
            if result.rows_affected() != 1 {
                return Err(SnapshotError::Missing);
            }
            let (sql, args) = delete.build_sqlx(builder());
            sqlx::query_with(sqlx::AssertSqlSafe(sql), args)
                .execute(&mut *tx)
                .await
                .map_err(uncertain)?;
            tx.commit().await.map_err(uncertain)
        })
    }
}
