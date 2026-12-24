use prism3d_host_db::Pool;
use uuid::Uuid;

use super::store::{Outcome, Saved};
use super::vault::SettingsKey;

pub(super) async fn profile(pool: &Pool) -> sqlx::Result<Uuid> {
    let id = Uuid::new_v4();
    let insert = "insert into profiles (id, name) values ($1, 'A test profile')";
    match pool {
        Pool::Postgres(pool) => {
            sqlx::query(sqlx::AssertSqlSafe(insert))
                .bind(id)
                .execute(pool)
                .await?;
        }
        Pool::Sqlite(pool) => {
            sqlx::query(sqlx::AssertSqlSafe(insert))
                .bind(id)
                .execute(pool)
                .await?;
        }
    }
    Ok(id)
}

pub(super) fn test_key(byte: &str) -> SettingsKey {
    SettingsKey::from_hex(&byte.repeat(32)).expect("test settings key")
}

pub(super) fn saved(outcome: Outcome) -> Saved {
    let Outcome::Saved(saved) = outcome else {
        panic!("expected a saved provider, got {outcome:?}");
    };
    saved
}
