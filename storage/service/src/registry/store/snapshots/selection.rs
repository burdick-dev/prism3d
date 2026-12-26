use prism3d_contracts::snapshots_v1::{ManagedVersion, SnapshotError, SnapshotKey};
use sea_query::{Expr, ExprTrait, Func, InsertStatement, JoinType, LockType, Query};
use uuid::Uuid;

use super::{COLUMNS, PINS};
use crate::registry::store::{Disposition, Reclaim, State};

// Select only an exact live publication and its current verified backing.
// On PostgreSQL FOR SHARE orders this against both release and switch.
// On SQLite the set transition has already taken the writer lock.
pub(super) fn insert_pin(
    key: SnapshotKey,
    version: ManagedVersion,
) -> Result<InsertStatement, SnapshotError> {
    let reference = version.reference;
    let bytes =
        i64::try_from(reference.content.bytes).map_err(|_overflow| SnapshotError::Unverified)?;
    let backing = Func::coalesce([
        Expr::col(("p", "backing_object_id")),
        Expr::col(("p", "object_id")),
    ]);
    let source = Query::select()
        .expr(Uuid::from(key.id))
        .columns([
            ("p", "owner_id"),
            ("p", "object_id"),
            ("b", "object_id"),
            ("b", "location_id"),
            ("b", "bytes"),
            ("b", "sha256"),
            ("b", "stamp"),
        ])
        .from_as("storage_writes", "p")
        .join_as(
            JoinType::InnerJoin,
            "storage_writes",
            "b",
            Expr::col(("b", "object_id"))
                .eq(backing)
                .and(Expr::col(("b", "owner_id")).equals(("p", "owner_id"))),
        )
        .and_where(Expr::col(("p", "owner_id")).eq(Uuid::from(version.owner)))
        .and_where(Expr::col(("p", "object_id")).eq(Uuid::from(reference.object)))
        .and_where(Expr::col(("p", "disposition")).eq(Disposition::Published as i16))
        .and_where(Expr::col(("p", "release_id")).is_null())
        .and_where(Expr::col(("p", "reclaim")).eq(Reclaim::Retained as i16))
        .and_where(Expr::col(("p", "bytes")).eq(bytes))
        .and_where(Expr::col(("p", "sha256")).eq(reference.content.sha256.to_vec()))
        .and_where(Expr::col(("b", "bytes")).equals(("p", "bytes")))
        .and_where(Expr::col(("b", "sha256")).equals(("p", "sha256")))
        .and_where(Expr::col(("b", "state")).eq(State::Verified as i16))
        .and_where(
            Expr::col(("p", "backing_object_id"))
                .is_null()
                .or(verified_transfer()),
        )
        .lock(LockType::Share)
        .take();
    Ok(Query::insert()
        .into_table(PINS)
        .columns(["snapshot_id"].into_iter().chain(COLUMNS))
        .select_from(source)
        .expect("the selection supplies every physical pin field")
        .take())
}

fn verified_transfer() -> Expr {
    let transfer = Query::select()
        .column("write_id")
        .from("storage_transfers")
        .and_where(Expr::col("owner_id").equals(("b", "owner_id")))
        .and_where(Expr::col("write_id").equals(("b", "write_id")))
        .and_where(Expr::col("source_object_id").equals(("p", "object_id")))
        .and_where(Expr::col("source_location_id").equals(("p", "location_id")))
        .and_where(Expr::col("backing_reclaim").eq(Reclaim::Retained as i16))
        .take();
    Expr::col(("b", "disposition"))
        .eq(Disposition::Pending as i16)
        .and(Expr::exists(transfer))
}
