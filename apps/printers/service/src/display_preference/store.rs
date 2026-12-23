use sqlx::PgPool;
use uuid::Uuid;

use super::FleetView;

pub(super) async fn read(pool: &PgPool, profile: Uuid) -> sqlx::Result<FleetView> {
    sqlx::query_scalar(
        "select fleet_default_view from machine_profile_preferences where profile_id = $1",
    )
    .bind(profile)
    .fetch_optional(pool)
    .await
    .map(Option::unwrap_or_default)
}

pub(super) async fn save(
    pool: &PgPool,
    profile: Uuid,
    default_view: FleetView,
) -> sqlx::Result<bool> {
    let updated = sqlx::query(
        "insert into machine_profile_preferences (profile_id, fleet_default_view) values ($1, $2)
         on conflict (profile_id) do update set fleet_default_view = excluded.fleet_default_view",
    )
    .bind(profile)
    .bind(default_view)
    .execute(pool)
    .await?;
    Ok(updated.rows_affected() == 1)
}
