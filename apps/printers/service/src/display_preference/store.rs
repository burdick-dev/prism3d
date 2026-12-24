use sea_query::{Expr, ExprTrait, OnConflict, Query};
use uuid::Uuid;

use super::FleetView;
use crate::{database::Pool, query_pool};

const PREFERENCES: &str = "machine_profile_preferences";

pub(super) async fn read(pool: &Pool, profile: Uuid) -> sqlx::Result<FleetView> {
    let statement = Query::select()
        .column("fleet_default_view")
        .from(PREFERENCES)
        .and_where(Expr::col("profile_id").eq(profile))
        .take();
    query_pool!(pool, statement, query_scalar_with, fetch_optional).map(Option::unwrap_or_default)
}

pub(super) async fn save(
    pool: &Pool,
    profile: Uuid,
    default_view: FleetView,
) -> sqlx::Result<bool> {
    let view = match default_view {
        FleetView::Cards => "cards",
        FleetView::Compact => "compact",
        FleetView::Cameras => "cameras",
    };
    let statement = Query::insert()
        .into_table(PREFERENCES)
        .columns(["profile_id", "fleet_default_view"])
        .values([Expr::val(profile), Expr::val(view)])
        .expect("each display preference column has a value")
        .on_conflict(
            OnConflict::column("profile_id")
                .update_column("fleet_default_view")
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
    async fn only_the_profile_that_saves_a_view_reads_that_default() {
        let db = Database::new().await;
        let profile = Uuid::from_u128(1);
        let other = Uuid::from_u128(2);
        save(&db.pool, profile, FleetView::Compact).await.unwrap();
        save(&db.pool, profile, FleetView::Cameras).await.unwrap();

        assert!(matches!(
            read(&db.pool, profile).await.unwrap(),
            FleetView::Cameras,
        ));
        assert!(matches!(
            read(&db.pool, other).await.unwrap(),
            FleetView::Cards,
        ));
    }
}
