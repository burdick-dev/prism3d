use sqlx::PgPool;
use uuid::Uuid;

use super::Preferences;

pub(super) async fn read(pool: &PgPool, profile: Uuid) -> Result<Option<Preferences>, sqlx::Error> {
    sqlx::query_as(
        "select camera_live_feeds as live_feeds,
                camera_max_live_feeds as max_live_feeds,
                camera_snapshot_interval_seconds as snapshot_interval_seconds,
                camera_show_without_camera as show_without_camera,
                nullif(camera_max_fps, 0::smallint) as max_fps
           from profiles where id = $1",
    )
    .bind(profile)
    .fetch_optional(pool)
    .await
}

pub(super) async fn save(
    pool: &PgPool,
    profile: Uuid,
    preferences: Preferences,
) -> Result<bool, sqlx::Error> {
    let updated = sqlx::query(
        "update profiles
            set camera_live_feeds = $1,
                camera_max_live_feeds = $2,
                camera_snapshot_interval_seconds = $3,
                camera_show_without_camera = $4,
                camera_max_fps = coalesce($5, camera_max_fps)
          where id = $6",
    )
    .bind(preferences.live_feeds)
    .bind(preferences.max_live_feeds)
    .bind(preferences.snapshot_interval_seconds)
    .bind(preferences.show_without_camera)
    .bind(preferences.max_fps)
    .bind(profile)
    .execute(pool)
    .await?;
    Ok(updated.rows_affected() == 1)
}
