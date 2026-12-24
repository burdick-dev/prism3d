use super::*;
use project_service::retention::{Change, Error, Reference, State, Target};
use revisions::{Library, file, upload, uuid};

fn hold(case: &Library, revision: Uuid) -> Reference {
    Reference {
        id: Uuid::new_v4(),
        profile: case.writer,
        target: Target::Revision {
            project: case.id,
            revision,
        },
    }
}

async fn revision(case: &Library, parent: Option<Uuid>) -> Value {
    let form = upload(Uuid::new_v4(), "plate.gcode", b"G01 X2 E1\n", parent);
    case.save(form, 201).await
}

#[tokio::test]
async fn release_is_per_claim_and_uncertain_starts_need_reconciliation() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let pool = case.api.pool();
    let first = revision(&case, None).await;
    let second = revision(&case, Some(uuid(&first["revision_id"]))).await;
    let middle = uuid(&second["revision_id"]);
    revision(&case, Some(middle)).await;
    let status =
        |history: Value| file(&history, &first["file_id"])["revisions"][1]["retention"].clone();
    assert_eq!(status(case.files(case.writer).await), "kept");
    let a = hold(&case, middle);
    let b = hold(&case, middle);
    let (one, two) = tokio::join!(a.acquire(pool), a.acquire(pool));
    assert_eq!(one.unwrap(), State::Pending);
    assert_eq!(two.unwrap(), State::Pending);
    assert_eq!(b.acquire(pool).await.unwrap(), State::Pending);
    assert_eq!(status(case.files(case.writer).await), "protected");
    assert_eq!(a.apply(pool, Change::Start).await.unwrap(), State::Live);
    assert_eq!(
        a.apply(pool, Change::Uncertain).await.unwrap(),
        State::Uncertain
    );
    assert!(matches!(
        a.apply(pool, Change::Cancel).await,
        Err(Error::Conflict)
    ));
    assert!(matches!(
        a.apply(pool, Change::Start).await,
        Err(Error::Conflict)
    ));
    assert_eq!(
        b.apply(pool, Change::Cancel).await.unwrap(),
        State::Released
    );
    assert_eq!(b.acquire(pool).await.unwrap(), State::Released);
    let restarted = Api::start_on(case.api.database.clone(), storage.config()).await;
    assert_eq!(a.acquire(restarted.pool()).await.unwrap(), State::Uncertain);
    assert_eq!(status(case.files(case.writer).await), "protected");
    assert_eq!(
        a.apply(pool, Change::Reconciled).await.unwrap(),
        State::Released
    );
    assert_eq!(status(case.files(case.writer).await), "kept");
    assert_eq!(case.files(case.writer).await["generation"], 4);
}

#[tokio::test]
async fn a_late_print_record_wins_over_release_even_after_revocation_without_exposing_its_id() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let pool = case.api.pool();
    let first = revision(&case, None).await;
    let second = revision(&case, Some(uuid(&first["revision_id"]))).await;
    let middle = uuid(&second["revision_id"]);
    let pending = hold(&case, middle);
    let reader = lineage::add_reader(&case).await;
    let denied = Reference {
        profile: reader,
        ..pending
    };
    assert!(matches!(
        denied.acquire(pool).await,
        Err(Error::Unavailable)
    ));
    pending.acquire(pool).await.unwrap();
    let other = Reference {
        id: pending.id,
        ..hold(&case, uuid(&first["revision_id"]))
    };
    assert!(matches!(other.acquire(pool).await, Err(Error::Conflict)));
    assert!(matches!(
        other.apply(pool, Change::Cancel).await,
        Err(Error::Unavailable)
    ));
    pending.apply(pool, Change::Start).await.unwrap();
    owner_sql!(
        pool,
        sqlx::query("delete from project_members where project_id=$1 and profile_id=$2")
            .bind(case.id)
            .bind(case.writer),
        execute
    )
    .unwrap();
    assert!(matches!(
        pending.acquire(pool).await,
        Err(Error::Unavailable)
    ));
    assert!(matches!(
        pending.apply(pool, Change::Start).await,
        Err(Error::Unavailable)
    ));
    let (record, release) = tokio::join!(
        pending.apply(pool, Change::PrintRecorded),
        pending.apply(pool, Change::Reconciled)
    );
    assert_eq!(record.unwrap(), State::Printed);
    assert!(matches!(release.unwrap(), State::Released | State::Printed));
    assert_eq!(
        pending.apply(pool, Change::PrintRecorded).await.unwrap(),
        State::Printed
    );
    assert_eq!(
        pending.apply(pool, Change::Reconciled).await.unwrap(),
        State::Printed
    );
    let history = case.files(reader).await;
    assert_eq!(
        file(&history, &first["file_id"])["revisions"][1]["retention"],
        "protected"
    );
    assert!(!history.to_string().contains(&pending.id.to_string())); // allow-text-assert: the print record id is private
}

#[tokio::test]
async fn a_hold_follows_the_revision_across_a_move_but_never_claims_a_legacy_rebuild() {
    let storage = Rustfs::start().await;
    let case = moves::LibraryMove::start(&storage, &storage.server.endpoint).await;
    let project = project_id(&case.project);
    let revision = uuid(&case.project["revision_id"]);
    let reference = Reference {
        id: Uuid::new_v4(),
        profile: case.writer,
        target: Target::Revision { project, revision },
    };
    let pool = case.api.pool();
    reference.acquire(pool).await.unwrap();
    case.move_to(case.writer, &case.project, &case.archive, 200)
        .await;
    assert_eq!(reference.acquire(pool).await.unwrap(), State::Pending);
    let path = format!("/{project}/revisions/{revision}/original");
    let original = case.api.get(&path, Some(case.writer)).await;
    assert_eq!(original.bytes().await.unwrap(), fixture());
    reference.apply(pool, Change::Cancel).await.unwrap();

    // Legacy manifests can still be rebuilt, but have no exact original.
    owner_sql!(
        pool,
        sqlx::query("update project_file_revisions set original=null where id=$1").bind(revision),
        execute
    )
    .unwrap();
    let another = Reference {
        id: Uuid::new_v4(),
        ..reference
    };
    assert!(matches!(
        another.acquire(pool).await,
        Err(Error::Unavailable)
    ));
}

#[tokio::test]
async fn holds_and_pins_protect_ancestry_but_not_equal_sibling_bytes() {
    let storage = Rustfs::start().await;
    let case = Library::start(&storage).await;
    let root = revision(&case, None).await;
    let parent = revision(&case, Some(uuid(&root["revision_id"]))).await;
    let id = uuid(&parent["revision_id"]);
    let child = revision(&case, Some(id)).await;
    let child = uuid(&child["revision_id"]);
    revision(&case, Some(id)).await;
    let states = |history: Value| {
        file(&history, &root["file_id"])["revisions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["retention"].clone())
            .collect::<Vec<_>>()
    };
    let pin = format!("revisions/{child}/pin");
    case.put(&pin, json!({"pinned":true}), 200).await;
    let protected = ["protected", "protected", "protected", "kept"];
    assert_eq!(states(case.files(case.writer).await), protected);
    let reference = hold(&case, child);
    reference.acquire(case.api.pool()).await.unwrap();
    case.put(&pin, json!({"pinned":false}), 200).await;
    assert_eq!(states(case.files(case.writer).await), protected);
    reference
        .apply(case.api.pool(), Change::Cancel)
        .await
        .unwrap();
    assert_eq!(
        states(case.files(case.writer).await),
        ["protected", "kept", "kept", "kept"]
    );
    let input = json!({"revision_ids":[child]}).to_string();
    let output = upload(Uuid::new_v4(), "other.gcode", b"G1 X2 E2\n", None);
    case.save(output.text("derivation", input), 201).await;
    assert_eq!(states(case.files(case.writer).await), protected);
}
