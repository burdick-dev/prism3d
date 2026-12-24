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
