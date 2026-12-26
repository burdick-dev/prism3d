use prism3d_contracts::snapshots_v1::{Module, SnapshotError};
use prism3d_contracts::storage::objects_v1::ObjectRef;
use prism3d_snapshots::{Config, Database, Participant, Schema, View};
use sea_query::Query;
use uuid::Uuid;

use super::{LocalRegistry, POSTGRES, SQLITE, Store};

impl LocalRegistry {
    /// Bind the registry image separately from `snapshots`, the version pin
    /// port. The release supplies independently verified installation lineage.
    /// Only business owners can decide which publications are committed.
    #[must_use]
    pub fn snapshot(&self, config: Config, lineage: Uuid) -> Participant {
        let db = match &self.store {
            Store::Postgres(db) => Database::postgres(db, &POSTGRES),
            Store::Sqlite(db) => Database::sqlite(db, &SQLITE),
        };
        db.participant(
            config,
            Schema {
                module: Module::Storage,
                tables: &[
                    "_sqlx_migrations",
                    "storage_locations",
                    "storage_write_budget",
                    "storage_writes",
                    "storage_local_enrollments",
                    "storage_installation",
                    "storage_policies",
                    "storage_policy_assignments",
                    "storage_transfers",
                    "storage_snapshot_sets",
                    "storage_snapshot_pins",
                ],
                sequences: &[],
                inventory: Some(Box::new(move |view| Box::pin(registry(view, lineage)))),
            },
        )
    }
}

async fn registry(mut view: View<'_>, lineage: Uuid) -> Result<Vec<ObjectRef>, SnapshotError> {
    let query = Query::select()
        .column("lineage")
        .from("storage_installation")
        .take();
    if view.all::<(Uuid,)>(query).await? != [(lineage,)] {
        return Err(SnapshotError::Diverged);
    }
    Ok(Vec::new())
}
