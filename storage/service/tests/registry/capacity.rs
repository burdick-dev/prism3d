use uuid::Uuid;

// Exercise the actual v6 tables and SQLx history on each engine. Only an
// abandoned reservation without a possible candidate can be credited.
macro_rules! check_upgrade {
    ($pool:expr, $history:literal) => {{
        let pool = $pool;
        let migrations = sqlx::migrate!($history);
        migrations.run_to(6, pool).await.unwrap();
        let location = Uuid::new_v4();
        sqlx::query(
            "insert into storage_locations (id, name, name_key, revision, root_key, marker)
             values ($1, 'Data', 'data', $2, 'disk', $3)",
        )
        .bind(location)
        .bind(Uuid::new_v4())
        .bind(Uuid::new_v4())
        .execute(pool)
        .await
        .unwrap();
        for (bytes, state, disposition, release) in [
            (0_i64, 0_i16, 0_i16, None),
            (10, 0, 2, None),
            (8000, 0, 2, None),
            (5000, 1, 2, None),
            (6000, 2, 0, None),
            (7000, 3, 1, Some(Uuid::new_v4())),
        ] {
            sqlx::query(
                "insert into storage_writes
                    (owner_id, write_id, object_id, location_id, bytes, sha256,
                     state, stamp, disposition, release_id)
                 values ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
            )
            .bind(Uuid::new_v4())
            .bind(Uuid::new_v4())
            .bind(Uuid::new_v4())
            .bind(location)
            .bind(bytes)
            .bind(vec![1_u8; 32])
            .bind(state)
            .bind((state >= 2).then(|| vec![2_u8; 32]))
            .bind(disposition)
            .bind(release)
            .execute(pool)
            .await
            .unwrap();
        }
        migrations.run_to(7, pool).await.unwrap();
        let before: (i64, i64) =
            sqlx::query_as("select charged_bytes, pending_bytes from storage_locations")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(before, (34_192, 21_192));
        migrations.run(pool).await.unwrap();
        migrations.run(pool).await.unwrap();
        let totals: (i64, i64) =
            sqlx::query_as("select charged_bytes, pending_bytes from storage_locations")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!(totals, (22_096, 9096));
        let retained: i64 = sqlx::query_scalar(
            "select count(*) from storage_writes where release_id is not null and reclaim = 0",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        assert_eq!(retained, 1);
        let policies: i64 = sqlx::query_scalar("select count(*) from storage_policies")
            .fetch_one(pool)
            .await
            .unwrap();
        let assignments: i64 =
            sqlx::query_scalar("select count(*) from storage_policy_assignments")
                .fetch_one(pool)
                .await
                .unwrap();
        assert_eq!((policies, assignments), (0, 0));
    }};
}

#[tokio::test]
async fn sqlite_rebuilds_location_charges_from_existing_writes() {
    let pool = sqlx::SqlitePool::connect("sqlite::memory:").await.unwrap();
    check_upgrade!(&pool, "./migrations/sqlite");
}

#[tokio::test]
async fn postgres_rebuilds_location_charges_from_existing_writes() {
    let db = test_support::postgres().await;
    check_upgrade!(&db.pool, "./migrations/postgres");
}
