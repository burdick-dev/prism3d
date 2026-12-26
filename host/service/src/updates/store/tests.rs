use test_support::HostDatabase;

use super::{disable, enable, read, save};

#[tokio::test]
async fn repeated_opt_in_keeps_the_committed_result_and_revision() {
    let database = HostDatabase::start().await;
    let mut tx = database.pool.begin().await.unwrap();
    assert!(read(&mut tx).await.unwrap().is_none());
    let initial = enable(&mut tx).await.unwrap();
    assert_eq!(initial.result, None);
    let result = r#"{"version":"1.2.3"}"#;
    assert!(save(&mut tx, initial.revision, result).await.unwrap());
    let saved = read(&mut tx).await.unwrap().unwrap();
    assert_ne!(saved.revision, initial.revision);
    tx.commit().await.unwrap();

    let mut tx = database.pool.begin().await.unwrap();
    let repeated = enable(&mut tx).await.unwrap();
    assert_eq!(repeated.revision, saved.revision);
    assert_eq!(repeated.result.as_deref(), Some(result));
}

#[tokio::test]
async fn concurrent_checks_can_only_publish_one_result_for_a_revision() {
    let database = HostDatabase::start().await;
    let mut tx = database.pool.begin().await.unwrap();
    let revision = enable(&mut tx).await.unwrap().revision;
    tx.commit().await.unwrap();

    let publish = async |result: &str| {
        let mut tx = database.pool.begin().await.unwrap();
        let won = save(&mut tx, revision, result).await.unwrap();
        tx.commit().await.unwrap();
        won
    };
    let first = r#"{"version":"1.2.3"}"#;
    let second = r#"{"version":"1.2.4"}"#;
    let (first_won, second_won) = tokio::join!(publish(first), publish(second));
    assert_ne!(first_won, second_won);
    let mut tx = database.pool.begin().await.unwrap();
    let saved = read(&mut tx).await.unwrap().unwrap();
    let expected = if first_won { first } else { second };
    assert_eq!(saved.result.as_deref(), Some(expected));
}

#[tokio::test]
async fn opting_out_erases_the_result_and_fences_late_checks_even_after_reenabling() {
    let database = HostDatabase::start().await;
    let mut tx = database.pool.begin().await.unwrap();
    let initial = enable(&mut tx).await.unwrap();
    assert!(save(&mut tx, initial.revision, "{}").await.unwrap());
    let pending = read(&mut tx).await.unwrap().unwrap().revision;
    tx.commit().await.unwrap();

    let mut tx = database.pool.begin().await.unwrap();
    disable(&mut tx).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = database.pool.begin().await.unwrap();
    assert!(!save(&mut tx, pending, "{}").await.unwrap());
    assert!(read(&mut tx).await.unwrap().is_none());
    let fresh = enable(&mut tx).await.unwrap();
    assert_ne!(fresh.revision, pending);
    assert_eq!(fresh.result, None);
    assert!(!save(&mut tx, pending, "{}").await.unwrap());
    assert!(save(&mut tx, fresh.revision, "{}").await.unwrap());
}
