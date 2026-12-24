use sea_query::{Expr, ExprTrait, Func, OnConflict, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use super::{LiveFeeds, Preferences};

const PREFERENCES: &str = "machine_profile_preferences";

pub(super) async fn read(pool: &PgPool, profile: Uuid) -> sqlx::Result<Preferences> {
    let (sql, args) = Query::select()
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
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
        .map(Option::unwrap_or_default)
}

pub(super) async fn save(
    pool: &PgPool,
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
    let (sql, args) = Query::insert()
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
        .build_sqlx(PostgresQueryBuilder);
    let updated = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(updated.rows_affected() == 1)
}
