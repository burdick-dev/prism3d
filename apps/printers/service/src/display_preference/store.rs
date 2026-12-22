use sqlx::PgPool;
use uuid::Uuid;

use super::FleetView;

pub(super) async fn read(pool: &PgPool, profile: Uuid) -> Result<Option<FleetView>, sqlx::Error> {
    sqlx::query_scalar("select fleet_default_view from profiles where id = $1")
        .bind(profile)
        .fetch_optional(pool)
        .await
}

pub(super) async fn save(
    pool: &PgPool,
    profile: Uuid,
    default_view: FleetView,
) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query("update profiles set fleet_default_view = $1 where id = $2")
        .bind(default_view)
        .bind(profile)
        .execute(pool)
        .await?;
    Ok(updated.rows_affected() == 1)
}
