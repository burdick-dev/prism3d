use sea_query::{Expr, ExprTrait, OnConflict, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

use super::FleetView;

const PREFERENCES: &str = "machine_profile_preferences";

pub(super) async fn read(pool: &PgPool, profile: Uuid) -> sqlx::Result<FleetView> {
    let (sql, args) = Query::select()
        .column("fleet_default_view")
        .from(PREFERENCES)
        .and_where(Expr::col("profile_id").eq(profile))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
        .map(Option::unwrap_or_default)
}

pub(super) async fn save(
    pool: &PgPool,
    profile: Uuid,
    default_view: FleetView,
) -> sqlx::Result<bool> {
    let view = match default_view {
        FleetView::Cards => "cards",
        FleetView::Compact => "compact",
        FleetView::Cameras => "cameras",
    };
    let (sql, args) = Query::insert()
        .into_table(PREFERENCES)
        .columns(["profile_id", "fleet_default_view"])
        .values([Expr::val(profile), Expr::val(view)])
        .expect("each display preference column has a value")
        .on_conflict(
            OnConflict::column("profile_id")
                .update_column("fleet_default_view")
                .to_owned(),
        )
        .build_sqlx(PostgresQueryBuilder);
    let updated = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    Ok(updated.rows_affected() == 1)
}
