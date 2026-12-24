use prism3d_host_db::{Engine, query_pool};
use sea_query::{Expr, ExprTrait, Func, Query};
use test_support::HostDatabase;
use uuid::Uuid;

use super::{record_supervisor_profile, register_supervisor};

#[tokio::test]
async fn supervisor_profile_has_no_local_grant_and_repeated_ingress_keeps_its_name() {
    let fixture = HostDatabase::start().await;
    let pool = &fixture.pool;
    let profile = Uuid::from_u128(1);
    let read_profile = || async {
        let printers = match pool.engine() {
            Engine::Postgres => Func::cust("array_to_json")
                .arg(Expr::col("printer_ids"))
                .into(),
            Engine::Sqlite => Expr::col("printer_ids"),
        };
        let statement = Query::select()
            .columns(["name", "suspended"])
            .expr(printers)
            .from("profiles")
            .and_where(Expr::col("id").eq(profile))
            .take();
        let (name, suspended, ids): (String, bool, Option<sqlx::types::Json<Vec<Uuid>>>) =
            query_pool!(pool, statement, query_as_with, fetch_one).unwrap();
        (name, suspended, ids.map(|ids| ids.0))
    };

    record_supervisor_profile(pool, profile.into())
        .await
        .unwrap();
    assert_eq!(
        read_profile().await,
        ("Home Assistant user".into(), true, Some(vec![]))
    );

    let rename = Query::update()
        .table("profiles")
        .value("name", "Renamed fixture")
        .and_where(Expr::col("id").eq(profile))
        .take();
    query_pool!(pool, rename, query_with, execute).unwrap();
    record_supervisor_profile(pool, profile.into())
        .await
        .unwrap();
    assert_eq!(
        read_profile().await,
        ("Renamed fixture".into(), true, Some(vec![]))
    );
}

#[tokio::test]
async fn supervisor_startup_does_not_adopt_a_host_waiting_for_local_enrollment() {
    let fixture = HostDatabase::start().await;
    let pool = &fixture.pool;
    prism3d_identity::profiles::setup_code(pool)
        .await
        .unwrap()
        .expect("the new local Host issues a setup code");

    assert!(matches!(
        register_supervisor(pool).await,
        Err(sqlx::Error::RowNotFound)
    ));
    let statement = Query::select()
        .column("url")
        .from("home_assistant_connection")
        .take();
    let source: Option<String> =
        query_pool!(pool, statement, query_scalar_with, fetch_optional).unwrap();
    assert_eq!(source, None);
}
