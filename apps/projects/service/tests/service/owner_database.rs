use project_service::{StartError, start};

#[tokio::test]
async fn a_peer_database_is_refused_before_projects_writes_or_binds() {
    let (projects, workshop, filament) = tokio::join!(
        test_support::postgres(),
        test_support::migrated_by_prism3d(),
        test_support::postgres(),
    );
    // A partial install without migration history must not look like an empty
    // database. Use a second schema to check the whole database, not search_path.
    sqlx::raw_sql(
        "create schema inventory; create table inventory.spools (mass int);
         insert into inventory.spools values (417)",
    )
    .execute(&filament.pool)
    .await
    .unwrap();
    let taken = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    for peer in [&workshop, &filament] {
        let error = start(&peer.url, taken.local_addr().unwrap())
            .await
            .expect_err("the owner check must refuse before bind");
        assert!(matches!(error, StartError::SharedDatabase), "{error}");
        assert!(!super::has_migration_history(&peer.pool).await);
    }
    let grams: i32 = sqlx::query_scalar("select mass from inventory.spools")
        .fetch_one(&filament.pool)
        .await
        .unwrap();
    assert_eq!(grams, 417);
    drop(
        start(&projects.url, "127.0.0.1:0".parse().unwrap())
            .await
            .expect("a separate owner store can serve next to both peers"),
    );
    assert!(super::has_migration_history(&projects.pool).await);
}
