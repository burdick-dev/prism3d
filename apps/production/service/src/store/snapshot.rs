use prism3d_contracts::snapshots_v1::Module;
use prism3d_snapshots::{Config, Database, Participant, Schema};

use super::{POSTGRES, Pool, SQLITE, Store};

impl Store {
    /// Include the queue's preparation journal, not duplicate pins: Projects
    /// owns the private artifacts and revisions retained for those requests.
    #[must_use]
    pub fn snapshot(&self, config: Config) -> Participant {
        let db = match &self.0 {
            Pool::Postgres(db) => Database::postgres(db, &POSTGRES),
            Pool::Sqlite(db) => Database::sqlite(db, &SQLITE),
        };
        db.participant(
            config,
            Schema {
                module: Module::Production,
                tables: &[
                    "_sqlx_migrations",
                    "submissions",
                    "plate_requests",
                    "reservations",
                    "request_input_preparations",
                ],
                sequences: &["plate_requests_position_seq"],
                inventory: None,
            },
        )
    }
}
