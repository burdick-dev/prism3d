use sqlx::PgPool;
use uuid::Uuid;

use super::Preferences;

pub(super) async fn read(pool: &PgPool, profile: Uuid) -> sqlx::Result<Preferences> {
    sqlx::query_as(
        "select camera_live_feeds as live_feeds,
                camera_max_live_feeds as max_live_feeds,
                camera_snapshot_interval_seconds as snapshot_interval_seconds,
                camera_show_without_camera as show_without_camera,
                nullif(camera_max_fps, 0::smallint) as max_fps
           from machine_profile_preferences where profile_id = $1",
    )
    .bind(profile)
    .fetch_optional(pool)
    .await
    .map(Option::unwrap_or_default)
}

pub(super) async fn save(
    pool: &PgPool,
    profile: Uuid,
    preferences: Preferences,
) -> sqlx::Result<bool> {
    let updated = sqlx::query(
        "insert into machine_profile_preferences as saved (
            profile_id, camera_live_feeds, camera_max_live_feeds, camera_snapshot_interval_seconds,
            camera_show_without_camera, camera_max_fps
         ) values ($1, $2, $3, $4, $5, coalesce($6, 0::smallint))
         on conflict (profile_id) do update set
            camera_live_feeds = excluded.camera_live_feeds,
            camera_max_live_feeds = excluded.camera_max_live_feeds,
            camera_snapshot_interval_seconds = excluded.camera_snapshot_interval_seconds,
            camera_show_without_camera = excluded.camera_show_without_camera,
            camera_max_fps = coalesce($6, saved.camera_max_fps)",
    )
    .bind(profile)
    .bind(preferences.live_feeds)
    .bind(preferences.max_live_feeds)
    .bind(preferences.snapshot_interval_seconds)
    .bind(preferences.show_without_camera)
    .bind(preferences.max_fps)
    .execute(pool)
    .await?;
    Ok(updated.rows_affected() == 1)
}
