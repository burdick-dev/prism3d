use super::*;
use crate::test_database::Database;

#[tokio::test]
async fn a_stale_policy_revision_cannot_replace_the_saved_threshold() {
    let db = Database::new().await;
    let initial = store::read(&db.pool).await.unwrap();
    assert_eq!(initial.threshold, Threshold::FirstFlow);
    let mut tx = db.pool.begin().await.unwrap();
    let saved = store::save(
        &mut tx,
        Policy {
            threshold: Threshold::Completion,
            revision: initial.revision,
        },
    )
    .await
    .unwrap()
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(saved.threshold, Threshold::Completion);
    assert_ne!(saved.revision, initial.revision);

    let mut tx = db.pool.begin().await.unwrap();
    let stale = store::save(
        &mut tx,
        Policy {
            threshold: Threshold::Acceptance,
            revision: initial.revision,
        },
    )
    .await
    .unwrap();
    assert!(stale.is_none());
    tx.rollback().await.unwrap();
    let retained = store::read(&db.pool).await.unwrap();
    assert_eq!(retained.threshold, Threshold::Completion);
    assert_eq!(retained.revision, saved.revision);
}

#[tokio::test]
async fn an_unknown_stored_policy_does_not_select_a_recording_threshold() {
    use crate::database::Pool;

    let db = Database::new().await;
    // Simulate policy data from an unsupported writer without weakening either
    // baseline's accepted values.
    match &db.pool {
        Pool::Postgres(pool) => {
            sqlx::query("alter type print_threshold add value 'future_policy'")
                .execute(pool)
                .await
                .unwrap();
            sqlx::query("update print_recording_policy set threshold = 'future_policy'")
                .execute(pool)
                .await
                .unwrap();
        }
        Pool::Sqlite(pool) => {
            let mut connection = pool.acquire().await.unwrap();
            connection.close_on_drop();
            sqlx::raw_sql(
                "pragma ignore_check_constraints = on;
                 update print_recording_policy set threshold = 'future_policy';",
            )
            .execute(&mut *connection)
            .await
            .unwrap();
        }
    }
    assert!(matches!(
        store::read(&db.pool).await,
        Err(sqlx::Error::Protocol(_))
    ));
}
