use super::*;
use project_service::retention::{Change, Error, Reference, State, Target};

async fn status(api: &Api, profile: Uuid, id: Uuid) -> Value {
    response_json(get(api, profile, id, "/pin").await, 200).await
}

async fn pin(api: &Api, profile: Uuid, id: Uuid, body: Value, expected: u16) {
    let request = axum::http::Request::put(format!("/api/projects/artifacts/{id}/pin"))
        .header("X-Prism3D-Profile", profile.to_string())
        .header("Content-Type", "application/json")
        .body(axum::body::Body::from(body.to_string()))
        .unwrap();
    let response = api.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), expected);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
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
