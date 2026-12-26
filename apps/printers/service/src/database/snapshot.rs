use prism3d_contracts::snapshots_v1::Module;
use prism3d_snapshots::{Config, Database, Participant, Schema};
use uuid::Uuid;

use super::{Pool, migrations};
use crate::ClipStorage;

/// Stable Storage namespace shared by clip publications and Machines snapshots.
pub const MACHINES: Uuid = Uuid::from_u128(0x9eb4a214_7070_4fa8_85a2_d71d92d9c7ef);

impl Pool {
    /// Register Machines for a coordinated installation snapshot.
    ///
    /// Supply the trusted Storage lineage used to bind clip storage, or `None`
    /// for an unbound owner. The namespace always follows clip publication.
    #[must_use]
    pub fn snapshot(&self, mut config: Config, lineage: Option<Uuid>) -> Participant {
        config.namespace = MACHINES.into();
        let (db, tables) = match self {
            Self::Sqlite(pool) => (
                Database::sqlite(pool, &migrations::SQLITE),
                migrations::SQLITE_TABLES,
            ),
            Self::Postgres(pool) => (
                Database::postgres(pool, &migrations::POSTGRES),
                migrations::POSTGRES_TABLES,
            ),
        };
        db.participant(
            config,
            Schema {
                module: Module::Machines,
                tables,
                sequences: &[],
                inventory: Some(Box::new(move |view| {
                    Box::pin(ClipStorage::inventory(view, lineage))
                })),
            },
        )
    }
}
