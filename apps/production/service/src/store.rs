mod database;
mod preparation;
mod queue;

use sqlx::{PgPool, SqlitePool};

pub use database::StartError;
pub use preparation::{PreparationError, RequestInputRecovery};
pub use queue::Entry;

/// The Production owner's database, never a peer's pool.
#[derive(Clone)]
pub struct Store(Pool);

#[derive(Clone)]
enum Pool {
    Postgres(PgPool),
    Sqlite(SqlitePool),
}
