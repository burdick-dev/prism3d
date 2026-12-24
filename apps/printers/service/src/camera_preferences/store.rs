use sea_query::{Expr, ExprTrait, Func, OnConflict, Query};
use uuid::Uuid;

use super::{LiveFeeds, Preferences};
use crate::{database::Pool, query_pool};

const PREFERENCES: &str = "machine_profile_preferences";

pub(super) async fn read(pool: &Pool, profile: Uuid) -> sqlx::Result<Preferences> {
    let statement = Query::select()
        .expr_as(Expr::col("camera_live_feeds"), "live_feeds")
        .expr_as(Expr::col("camera_max_live_feeds"), "max_live_feeds")
        .expr_as(
            Expr::col("camera_snapshot_interval_seconds"),
            "snapshot_interval_seconds",
        )
        .expr_as(
            Expr::col("camera_show_without_camera"),
            "show_without_camera",
        )
        .expr_as(
            Func::cust("nullif").args([Expr::col("camera_max_fps"), Expr::val(0_i16)]),
            "max_fps",
        )
        .from(PREFERENCES)
        .and_where(Expr::col("profile_id").eq(profile))
        .take();
    query_pool!(pool, statement, query_as_with, fetch_optional).map(Option::unwrap_or_default)
}

pub(super) async fn save(
    pool: &Pool,
    profile: Uuid,
    preferences: Preferences,
) -> sqlx::Result<bool> {
    let feeds = match preferences.live_feeds {
        LiveFeeds::All => "all",
        LiveFeeds::Limited => "limited",
        LiveFeeds::Paused => "paused",
    };
    let columns = [
        "camera_live_feeds",
        "camera_max_live_feeds",
        "camera_snapshot_interval_seconds",
        "camera_show_without_camera",
    ];
    let fps = Expr::val(preferences.max_fps);
    let statement = Query::insert()
        .into_table(PREFERENCES)
        .columns(
            ["profile_id"]
                .into_iter()
                .chain(columns)
                .chain(["camera_max_fps"]),
        )
        .values([
            Expr::val(profile),
            Expr::val(feeds),
            Expr::val(preferences.max_live_feeds),
            Expr::val(preferences.snapshot_interval_seconds),
            Expr::val(preferences.show_without_camera),
            Func::coalesce([fps.clone(), Expr::val(0_i16)]).into(),
        ])
        .expect("each camera preference column has a value")
        .on_conflict(
            OnConflict::column("profile_id")
                .update_columns(columns)
                .value(
                    "camera_max_fps",
                    Func::coalesce([fps, Expr::col((PREFERENCES, "camera_max_fps"))]),
                )
                .to_owned(),
        )
        .take();
    let updated = query_pool!(pool, statement, query_with, execute)?;
    Ok(updated.rows_affected() == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_database::Database;

    #[tokio::test]
    async fn an_omitted_frame_rate_preserves_the_saved_limit_and_zero_resets_it() {
        let db = Database::new().await;
        let profile = Uuid::from_u128(1);
        let limited = Preferences {
            live_feeds: LiveFeeds::Limited,
            max_live_feeds: 3,
            snapshot_interval_seconds: 30,
            show_without_camera: false,
            max_fps: Some(5),
        };
        save(&db.pool, profile, limited).await.unwrap();
        save(
            &db.pool,
            profile,
            Preferences {
                live_feeds: LiveFeeds::Paused,
                ..Preferences::default()
            },
        )
        .await
        .unwrap();
        let current = read(&db.pool, profile).await.unwrap();
        assert!(matches!(current.live_feeds, LiveFeeds::Paused));
        assert_eq!(current.max_fps, Some(5));

        save(
            &db.pool,
            profile,
            Preferences {
                max_fps: Some(0),
                ..current
            },
        )
        .await
        .unwrap();
        assert_eq!(read(&db.pool, profile).await.unwrap().max_fps, None);
    }
}
