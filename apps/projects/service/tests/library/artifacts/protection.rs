use super::*;
use project_service::retention::{Change, Error, Reference, State, Target};

async fn status(api: &Api, profile: Uuid, id: Uuid) -> Value {
    response_json(get(api, profile, id, "/pin").await, 200).await
}

pub(super) async fn pin(api: &Api, profile: Uuid, id: Uuid, body: Value, expected: u16) {
    let request = axum::http::Request::put(format!("/api/projects/artifacts/{id}/pin"))
        .header("X-Prism3D-Profile", profile.to_string())
        .header("Content-Type", "application/json")
        .body(axum::body::Body::from(body.to_string()))
        .unwrap();
    let response = api.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), expected);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
}

async fn staged_package(api: &Api, owner: Uuid) -> (Value, Vec<u8>) {
    let location = local::location(api, owner).await;
    let bytes = package(&[
        ("Metadata/plate_7.gcode", TOOLPATH),
        ("Metadata/plate_2.gcode", b"G1 X1 E0.2"),
    ]);
    let form = selection(Uuid::new_v4(), location, "parts.gcode.3mf", &bytes);
    let saved = response_json(send(api, owner, form).await, 201).await;
    (saved, bytes)
}

fn plate(profile: Uuid, artifact: Uuid, number: u32) -> Reference {
    Reference {
        id: Uuid::new_v4(),
        profile,
        target: Target::ArtifactPlate { artifact, number },
    }
}

#[tokio::test]
async fn parallel_plates_keep_the_package_until_each_execution_is_reconciled() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let owner = Uuid::new_v4();
    let (saved, bytes) = staged_package(&api, owner).await;
    let id = uuid(&saved["id"]);
    let two = plate(owner, id, 2);
    let seven = plate(owner, id, 7);
    let pool = api.pool();
    let (a, b) = tokio::join!(two.acquire(pool), seven.acquire(pool));
    assert_eq!(a.unwrap(), State::Pending);
    assert_eq!(b.unwrap(), State::Pending);
    let replacement = plate(owner, id, 2);
    assert_eq!(replacement.acquire(pool).await.unwrap(), State::Pending);
    assert_eq!(
        two.apply(pool, Change::Cancel).await.unwrap(),
        State::Released
    );
    assert_eq!(two.acquire(pool).await.unwrap(), State::Released);
    let (a, b) = tokio::join!(
        replacement.apply(pool, Change::Start),
        seven.apply(pool, Change::Start)
    );
    assert_eq!(a.unwrap(), State::Live);
    assert_eq!(b.unwrap(), State::Live);
    let (finished, disconnected) = tokio::join!(
        replacement.apply(pool, Change::Reconciled),
        seven.apply(pool, Change::Uncertain)
    );
    assert_eq!(finished.unwrap(), State::Released);
    assert_eq!(disconnected.unwrap(), State::Uncertain);

    let restarted = Api::start_on(api.postgres.clone(), storage.config()).await;
    let pool = restarted.pool();
    assert_eq!(seven.acquire(pool).await.unwrap(), State::Uncertain);
    assert!(matches!(
        seven.apply(pool, Change::Cancel).await,
        Err(Error::Conflict)
    ));
    assert_eq!(
        status(&restarted, owner, id).await,
        json!({"pinned":false,"protected":true})
    );
    check_original(&restarted, owner, &saved, &bytes).await;
    seven.apply(pool, Change::Reconciled).await.unwrap();
    assert_eq!(status(&restarted, owner, id).await["protected"], false);
    replacement
        .apply(pool, Change::PrintRecorded)
        .await
        .unwrap();
    assert_eq!(status(&restarted, owner, id).await["protected"], true);
    let library = response_json(restarted.get("", Some(owner)).await, 200).await;
    assert_eq!(library["projects"], json!([]));
}

#[tokio::test]
async fn a_hold_cannot_switch_or_drop_the_inspected_plate_on_retry_or_release() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let owner = Uuid::new_v4();
    let (saved, _) = staged_package(&api, owner).await;
    let id = uuid(&saved["id"]);
    let pool = api.pool();
    let two = plate(owner, id, 2);
    for invalid in [
        plate(owner, id, 0),
        plate(owner, id, 1),
        plate(Uuid::new_v4(), id, 2),
    ] {
        assert!(matches!(
            invalid.acquire(pool).await,
            Err(Error::Unavailable)
        ));
    }
    assert_eq!(status(&api, owner, id).await["protected"], false);
    two.acquire(pool).await.unwrap();
    let seven = Target::ArtifactPlate {
        artifact: id,
        number: 7,
    };
    for target in [seven, Target::Artifact(id)] {
        let other = Reference { target, ..two };
        assert!(matches!(other.acquire(pool).await, Err(Error::Conflict)));
        assert!(matches!(
            other.apply(pool, Change::Cancel).await,
            Err(Error::Unavailable)
        ));
    }
    assert_eq!(two.acquire(pool).await.unwrap(), State::Pending);
    two.apply(pool, Change::Cancel).await.unwrap();
    let other = Reference {
        target: seven,
        ..two
    };
    assert!(matches!(
        other.apply(pool, Change::PrintRecorded).await,
        Err(Error::Unavailable)
    ));
    assert_eq!(status(&api, owner, id).await["protected"], false);
}

#[tokio::test]
async fn upgrading_does_not_assign_a_plate_to_an_uncertain_whole_package_hold() {
    let db = test_support::postgres().await;
    let pool = &db.pool;
    let mut migrations = sqlx::migrate!("./migrations");
    migrations.dangerous_set_table_name("_project_migrations");
    migrations.run_to(26, pool).await.unwrap();
    let owner = Uuid::new_v4();
    let id = Uuid::new_v4();
    let artifact = sqlx::query_scalar(
        "with location as (
             insert into project_storage_locations(name,kind) values ('Workshop','deployment') returning id
         ), package as (
             insert into project_artifacts(profile_id,upload_id,location_id,kind,original,plates,manifest,manifest_sha256)
             select $1,gen_random_uuid(),id,'sliced_3mf',
                    jsonb_build_object('file_name','parts.3mf','size',100,'sha256',repeat('a',64)),
                    '[{\"number\":2},{\"number\":7}]','{}',decode(repeat('b',64),'hex')
             from location returning id
         )
         insert into project_production_references(id,profile_id,artifact_id,state)
         select $2,$1,id,'uncertain' from package returning artifact_id",
    )
    .bind(owner)
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap();
    migrations.run(pool).await.unwrap();
    let original = Reference {
        id,
        profile: owner,
        target: Target::Artifact(artifact),
    };
    assert_eq!(original.acquire(pool).await.unwrap(), State::Uncertain);
    let numbered = Reference {
        id,
        ..plate(owner, artifact, 2)
    };
    assert!(matches!(numbered.acquire(pool).await, Err(Error::Conflict)));
    assert!(matches!(
        numbered.apply(pool, Change::Reconciled).await,
        Err(Error::Unavailable)
    ));
    assert_eq!(
        original.apply(pool, Change::Reconciled).await.unwrap(),
        State::Released
    );
}

#[tokio::test]
async fn an_artifact_pin_is_private_and_cannot_release_a_production_hold() {
    let storage = Rustfs::start().await;
    let api = Api::start(storage.config()).await;
    let owner = Uuid::new_v4();
    let other = Uuid::new_v4();
    let location = local::location(&api, owner).await;
    let form = || selection(Uuid::new_v4(), location, NAME, TOOLPATH);
    let saved = response_json(send(&api, owner, form()).await, 201).await;
    let id = uuid(&saved["id"]);
    let duplicate = response_json(send(&api, other, form()).await, 201).await;
    let reference = Reference {
        id: Uuid::new_v4(),
        profile: owner,
        target: Target::Artifact(id),
    };
    let denied = Reference {
        profile: other,
        ..reference
    };
    assert!(matches!(
        denied.acquire(api.pool()).await,
        Err(Error::Unavailable)
    ));
    response_json(get(&api, other, id, "/pin").await, 404).await;
    pin(&api, other, id, json!({"pinned":true}), 404).await;
    pin(
        &api,
        owner,
        id,
        json!({"pinned":false,"state":"released"}),
        422,
    )
    .await;
    let free = json!({"pinned":false,"protected":false});
    assert_eq!(status(&api, owner, id).await, free);
    pin(&api, owner, id, json!({"pinned":true}), 200).await;
    assert_eq!(
        status(&api, owner, id).await,
        json!({"pinned":true,"protected":true})
    );
    reference.acquire(api.pool()).await.unwrap();
    pin(&api, owner, id, json!({"pinned":false}), 200).await;
    let held = json!({"pinned":false,"protected":true});
    assert_eq!(status(&api, owner, id).await, held);
    assert_eq!(status(&api, other, uuid(&duplicate["id"])).await, free);
    assert!(matches!(
        denied.apply(api.pool(), Change::Cancel).await,
        Err(Error::Unavailable)
    ));
    reference.apply(api.pool(), Change::Cancel).await.unwrap();
    assert_eq!(status(&api, owner, id).await, free);
    assert_eq!(
        reference
            .apply(api.pool(), Change::PrintRecorded)
            .await
            .unwrap(),
        State::Printed
    );
    let restarted = Api::start_on(api.postgres.clone(), storage.config()).await;
    assert_eq!(status(&restarted, owner, id).await, held);
    check_original(&restarted, owner, &saved, TOOLPATH).await;
}
