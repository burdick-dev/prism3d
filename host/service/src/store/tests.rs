use test_support::host_database;
use uuid::Uuid;

use super::{record_supervisor_profile, register_supervisor};

#[tokio::test]
async fn supervisor_profile_has_no_local_grant_and_repeated_ingress_keeps_its_name() {
    let fixture = host_database().await;
    let pool = &fixture.pool;
    let profile = Uuid::from_u128(1);
    let read_profile = || {
        sqlx::query_as::<_, (String, bool, Option<Vec<Uuid>>)>(
            "select name, suspended, printer_ids from profiles where id = $1",
        )
        .bind(profile)
        .fetch_one(pool)
    };

    record_supervisor_profile(pool, profile.into())
        .await
        .unwrap();
    assert_eq!(
        read_profile().await.unwrap(),
        ("Home Assistant user".into(), true, Some(vec![]))
    );

    sqlx::query("update profiles set name = 'Renamed fixture' where id = $1")
        .bind(profile)
        .execute(pool)
        .await
        .unwrap();
    record_supervisor_profile(pool, profile.into())
        .await
        .unwrap();
    assert_eq!(
        read_profile().await.unwrap(),
        ("Renamed fixture".into(), true, Some(vec![]))
    );
}

#[tokio::test]
async fn supervisor_startup_does_not_adopt_a_host_waiting_for_local_enrollment() {
    let fixture = host_database().await;
    let pool = &fixture.pool;
    prism3d_identity::profiles::setup_code(pool)
        .await
        .unwrap()
        .expect("the new local Host issues a setup code");

    assert!(matches!(
        register_supervisor(pool).await,
        Err(sqlx::Error::RowNotFound)
    ));
    let source: Option<String> = sqlx::query_scalar("select url from home_assistant_connection")
        .fetch_optional(pool)
        .await
        .unwrap();
    assert_eq!(source, None);
}
