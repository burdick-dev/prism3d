use prism3d_contracts::storage::objects_v1::{Content, ObjectRef};

use super::*;
use crate::test_database::{database, sql};

#[tokio::test]
async fn two_attempts_loaded_before_admission_share_the_same_input_holds() {
    let db = database().await;
    let pool = &db.pool;
    let project = Uuid::new_v4();
    let source = Uuid::new_v4();
    let destination = Uuid::new_v4();
    sql!(
        pool,
        query,
        "insert into project_storage_locations(id, name, kind)
         values ($1, 'Source', 'managed'), ($2, 'Archive', 'managed')",
        [source, destination],
        execute
    )
    .unwrap();
    sql!(
        pool,
        query,
        "insert into projects(id, title, location_id) values ($1, 'Bracket', $2)",
        [project, source],
        execute
    )
    .unwrap();
    let selection = Selection {
        fingerprint: [7; 32],
        eligible_since: std::time::UNIX_EPOCH,
        revisions: Vec::new(),
        references: vec![ObjectRef {
            object: Uuid::new_v4().into(),
            content: Content {
                bytes: 9,
                sha256: [3; 32],
            },
        }],
    };
    let assignment = PolicyAssignment {
        subject: PolicySubject(project),
        policy: PolicyVersion {
            id: Uuid::new_v4(),
            revision: Uuid::new_v4(),
        },
        revision: Uuid::new_v4(),
    };
    let mut tx = pool.begin().await.unwrap();
    save(
        &mut tx,
        assignment,
        Uuid::new_v4(),
        source,
        Uuid::new_v4(),
        &selection,
    )
    .await
    .unwrap();
    let first = load(&mut tx, project).await.unwrap().unwrap();
    let second = load(&mut tx, project).await.unwrap().unwrap();
    tx.commit().await.unwrap();
    first.start(pool, destination, &selection).await.unwrap();
    second.start(pool, destination, &selection).await.unwrap();
    assert_eq!(
        second.start(pool, source, &selection).await,
        Err(StorageError::Conflict)
    );
    let held: Vec<(Uuid, Uuid, Vec<u8>)> = sql!(
        pool,
        query_as,
        "select operation_id, destination_id, digest from project_tier_moves
         join project_tier_inputs using(operation_id)",
        [],
        fetch_all
    )
    .unwrap();
    assert_eq!(held, [(assignment.revision, destination, vec![3; 32])]);
}
