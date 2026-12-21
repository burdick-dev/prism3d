//! Drive the actual Projects upload, hold and original download on a separate
//! database. Only the printer is a protocol fixture.
use std::os::unix::fs::PermissionsExt;

use prism3d::production::{ArtifactStaging, DesktopPlate};
use project_service::retention::{Change, Reference, Target};
use reqwest::multipart::{Form, Part};
use tokio::fs;

use super::*;

#[path = "bed.rs"]
mod bed;

struct Projects {
    db: test_support::Postgres,
    directory: tempfile::TempDir,
    api: String,
    stage: ArtifactStaging,
    server: tokio::task::JoinHandle<()>,
}

impl Projects {
    async fn new() -> Self {
        let db = test_support::postgres().await;
        let directory = tempfile::Builder::new().prefix("").tempdir().unwrap();
        fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))
            .await
            .unwrap();
        let storage = fs::canonicalize(directory.path())
            .await
            .unwrap()
            .join("storage");
        fs::create_dir(&storage).await.unwrap();
        let config = project_service::Config::from_lookup(|key| {
            (key == "PROJECT_STORAGE_ROOTS").then(|| json!({"Vault": storage}).to_string())
        })
        .unwrap();
        let (listener, public, private) =
            project_service::start_with_staging(&db.url, "127.0.0.1:0".parse().unwrap(), config)
                .await
                .unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, public).await.unwrap() });
        let (socket, routes) = private.bind(directory.path()).await.unwrap();
        let server = tokio::spawn(async move { axum::serve(socket, routes).await.unwrap() });
        let stage = ArtifactStaging::connect(directory.path()).unwrap();
        Self {
            db,
            directory,
            api,
            stage,
            server,
        }
    }

    async fn upload(&self, owner: Uuid, printer: Uuid) -> DesktopPlate {
        self.upload_bytes(owner, printer, ORIGINAL).await
    }

    async fn upload_bytes(&self, owner: Uuid, printer: Uuid, bytes: &'static [u8]) -> DesktopPlate {
        let api = format!("{}/api/projects", self.api);
        let settings = format!("{api}/storage/settings");
        let client = common::client();
        let admin = |request: reqwest::RequestBuilder| {
            request
                .header("X-Prism3D-Profile", Uuid::new_v4().to_string())
                .header("X-Prism3D-Role", "admin")
        };
        let locations = admin(client.get(&settings))
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap();
        let saved = admin(client.put(&settings))
            .json(&json!({"action":"add_filesystem","name":"Archive","root":"Vault","revision":locations["revision"]}))
            .send().await.unwrap().error_for_status().unwrap().json::<Value>().await.unwrap();
        let location = saved["locations"][0]["id"].as_str().unwrap();
        let form = Form::new()
            .text("upload_id", Uuid::new_v4().to_string())
            .text("location_id", location.to_owned())
            .part("file", Part::bytes(bytes).file_name("desktop.gcode"));
        let response = client
            .post(format!("{api}/artifacts"))
            .header("X-Prism3D-Profile", owner.to_string())
            .header("X-Prism3D-Import-Scope", owner.to_string())
            .header("X-Prism3D-Upload", "1")
            .multipart(form)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        let receipt = response.json::<Value>().await.unwrap();
        DesktopPlate {
            key: Uuid::new_v4(),
            prepared_for: owner,
            artifact: serde_json::from_value(receipt["id"].clone()).unwrap(),
            printer,
            requirements: original().requirements,
        }
    }

    fn private_client(&self) -> reqwest::Client {
        reqwest::Client::builder()
            .no_proxy()
            .unix_socket(self.directory.path().join("staging.sock"))
            .build()
            .unwrap()
    }

    async fn holds(&self) -> i64 {
        sqlx::query_scalar(
            "select count(*) from project_production_references where state='pending'",
        )
        .fetch_one(&self.db.pool)
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn u1_stages_the_protected_original_only_after_the_selected_feed_matches() {
    let w = Workshop::new().await;
    let (printer, device) = u1::machine(&w).await;
    let projects = Projects::new().await;
    let mut plate = projects.upload_bytes(w.owner, printer, u1::GCODE).await;
    plate.requirements.model = Some("snapmaker-u1".into());
    plate.requirements.materials = vec!["PETG".into()];
    let job = projects
        .stage
        .prepare(&w.app.state, &w.member, plate)
        .await
        .unwrap();
    let stage = || projects.stage.stage(&w.app.state, &w.member, job.id);
    let loaded = |material| {
        device.u1.lock().unwrap().as_mut().unwrap()["print_task_config"]["filament_type"][2] =
            json!(material);
    };
    loaded("PLA");
    assert!(matches!(
        stage().await,
        Err(Error::Preflight(prism3d::production::u1::Blocker::Filament))
    ));
    device.assert_transfers(0);
    assert_eq!(projects.holds().await, 2);
    loaded("PETG");
    assert_eq!(stage().await.unwrap(), Staged::Uploaded);
    assert_eq!(device.stored.lock().unwrap().as_ref().unwrap().1, u1::GCODE);
    assert_eq!(stage().await.unwrap(), Staged::Present);
    device.assert_transfers(1);
}

#[tokio::test]
async fn desktop_upload_and_preparation_are_not_transfers_and_retries_only_verify() {
    let w = Workshop::new().await;
    let printer = w.printer().await;
    let device = connect(&w, printer).await;
    let projects = Projects::new().await;
    let plate = projects.upload(w.owner, printer).await;
    assert!(w.queue().await.is_empty());
    assert_eq!(projects.holds().await, 0);
    let staging = &projects.stage;
    let prepare = || staging.prepare(&w.app.state, &w.member, plate.clone());
    let (first, second) = tokio::join!(prepare(), prepare());
    let job = first.unwrap();
    assert_eq!(job, second.unwrap());
    assert_eq!(projects.holds().await, 2);
    assert_eq!(w.queue().await.len(), 1);
    device.assert_transfers(0);
    assert!(matches!(
        staging.stage(&w.app.state, &w.admin, job.id).await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        staging.stage(&w.app.state, &w.other, job.id).await,
        Err(Error::Forbidden)
    ));
    let stage = || staging.stage(&w.app.state, &w.member, job.id);
    assert_eq!(stage().await.unwrap(), Staged::Uploaded);
    assert_eq!(device.stored.lock().unwrap().as_ref().unwrap().1, ORIGINAL);
    assert!(matches!(
        staging.review_bed(&w.app.state, &w.member, job.id).await,
        Err(Error::Unsupported)
    ));
    assert_eq!(prepare().await.unwrap(), job);
    assert_eq!(stage().await.unwrap(), Staged::Present);
    let hold = Reference {
        id: job.id,
        profile: w.owner,
        target: Target::Artifact(plate.artifact),
    };
    hold.apply(&projects.db.pool, Change::Cancel).await.unwrap();
    assert!(matches!(stage().await, Err(Error::Conflict)));
    assert!(matches!(prepare().await, Err(Error::Conflict)));
    assert_eq!(projects.holds().await, 1);
    device.assert_transfers(1);
}

#[tokio::test]
async fn inaccessible_ambiguous_or_retargeted_inputs_cannot_prepare_a_transfer() {
    let w = Workshop::new().await;
    let printer = w.printer().await;
    let device = connect(&w, printer).await;
    let projects = Projects::new().await;
    let plate = projects.upload(w.owner, printer).await;
    let prepare = |p| projects.stage.prepare(&w.app.state, &w.member, p);
    let mut changed = plate.clone();
    changed.prepared_for = Uuid::new_v4();
    assert!(matches!(prepare(changed).await, Err(Error::Forbidden)));
    let mut changed = plate.clone();
    changed.requirements.format = Format::Bgcode;
    assert!(matches!(prepare(changed).await, Err(Error::Unsupported)));
    let mut changed = plate.clone();
    changed.artifact = Uuid::new_v4();
    assert!(matches!(prepare(changed).await, Err(Error::Missing)));
    let plates = |value: Value| {
        sqlx::query("update project_artifacts set plates=$1 where id=$2")
            .bind(value)
            .bind(plate.artifact)
            .execute(&projects.db.pool)
    };
    plates(json!([{"number":1}])).await.unwrap();
    assert!(matches!(
        prepare(plate.clone()).await,
        Err(Error::Unsupported)
    ));
    assert_eq!(projects.holds().await, 0);
    assert!(w.queue().await.is_empty());
    plates(json!([{"number":null}])).await.unwrap();
    prepare(plate.clone()).await.unwrap();
    let mut changed = plate.clone();
    changed.printer = w.printer().await;
    assert!(matches!(prepare(changed).await, Err(Error::Conflict)));
    assert_eq!(projects.holds().await, 2);
    device.assert_transfers(0);
}

#[tokio::test]
async fn failed_reservation_retains_protection_but_never_queues_unassigned_work() {
    let w = Workshop::new().await;
    let printer = w.printer().await;
    let device = connect(&w, printer).await;
    let projects = Projects::new().await;
    let plate = projects.upload(w.owner, printer).await;
    let prepare = |p| projects.stage.prepare(&w.app.state, &w.member, p);
    let mut wrong = plate.clone();
    wrong.requirements.model = Some("wrong-machine".into());
    assert!(matches!(prepare(wrong).await, Err(Error::Unsupported)));
    assert!(w.queue().await.is_empty());
    let occupied = reserve(&w, printer, original()).await;
    assert!(matches!(prepare(plate.clone()).await, Err(Error::Conflict)));
    assert_eq!(w.queue().await.len(), 1);
    assert_eq!(projects.holds().await, 2);
    w.result(occupied, Outcome::Cancelled).await;
    let job = prepare(plate).await.unwrap();
    assert_eq!(w.queue().await.len(), 2);
    assert_eq!(projects.holds().await, 2);
    assert_eq!(job.printer_id, printer);
    device.assert_transfers(0);
}

#[tokio::test]
async fn changing_only_the_artifact_identity_during_the_probe_blocks_upload() {
    let w = Workshop::new().await;
    let printer = w.printer().await;
    let device = connect(&w, printer).await;
    let projects = Projects::new().await;
    let plate = projects.upload(w.owner, printer).await;
    let job = projects
        .stage
        .prepare(&w.app.state, &w.member, plate)
        .await
        .unwrap();
    *device.reply.lock().unwrap() = Reply::PauseProbe;
    let change = async {
        device.probing.notified().await;
        sqlx::query("update production_requests set artifact_id=gen_random_uuid() where id=$1")
            .bind(job.request_id)
            .execute(&w.db.pool)
            .await
            .unwrap();
        device.resume.notify_one();
    };
    let result = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(
            projects.stage.stage(&w.app.state, &w.member, job.id),
            change
        )
    })
    .await
    .unwrap();
    assert!(matches!(result.0, Err(Error::Conflict)));
    device.assert_transfers(0);
}

#[tokio::test]
async fn a_request_released_while_the_printer_is_probed_must_not_upload() {
    let w = Workshop::new().await;
    let printer = w.printer().await;
    let device = connect(&w, printer).await;
    let projects = Projects::new().await;
    let plate = projects.upload(w.owner, printer).await;
    let artifact = plate.artifact;
    let job = projects
        .stage
        .prepare(&w.app.state, &w.member, plate)
        .await
        .unwrap();
    *device.reply.lock().unwrap() = Reply::PauseProbe;
    let release = async {
        device.probing.notified().await;
        Reference {
            id: job.request_id,
            profile: w.owner,
            target: Target::Artifact(artifact),
        }
        .apply(&projects.db.pool, Change::Cancel)
        .await
        .unwrap();
        device.resume.notify_one();
    };
    let result = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(
            projects.stage.stage(&w.app.state, &w.member, job.id),
            release
        )
    })
    .await
    .unwrap();
    assert!(matches!(result.0, Err(Error::Conflict)));
    device.assert_transfers(0);
}

#[tokio::test]
async fn damaged_original_and_missing_service_do_not_consume_the_upload_attempt() {
    let w = Workshop::new().await;
    let printer = w.printer().await;
    let device = connect(&w, printer).await;
    let projects = Projects::new().await;
    let plate = projects.upload(w.owner, printer).await;
    let job = projects
        .stage
        .prepare(&w.app.state, &w.member, plate)
        .await
        .unwrap();
    let path = projects
        .directory
        .path()
        .join("storage")
        .join(format!("{:x}", Sha256::digest(ORIGINAL)));
    let saved = fs::read(&path).await.unwrap();
    fs::write(&path, b"damaged").await.unwrap();
    let stage = || projects.stage.stage(&w.app.state, &w.member, job.id);
    assert!(matches!(stage().await, Err(Error::OriginalUnavailable)));
    device.assert_transfers(0);
    fs::write(path, saved).await.unwrap();
    assert_eq!(stage().await.unwrap(), Staged::Uploaded);
    projects.server.abort();
    let _ = projects.server.await;
    let disconnected = ArtifactStaging::connect(projects.directory.path()).unwrap();
    assert!(matches!(
        disconnected.stage(&w.app.state, &w.member, job.id).await,
        Err(Error::OriginalUnavailable)
    ));
    device.assert_transfers(1);
}

#[tokio::test]
async fn the_staging_socket_is_not_a_second_public_projects_api() {
    let projects = Projects::new().await;
    let client = common::client();
    for operation in ["prepare", "original", "check", "activate", "uncertain"] {
        let response = client
            .post(format!("{}/gcode/{operation}", projects.api))
            .header("X-Prism3D-Profile", Uuid::new_v4().to_string())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 404);
    }
    let private = projects.private_client();
    assert_eq!(
        private
            .get("http://localhost/api/projects/library")
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    assert_eq!(
        private
            .post("http://localhost/gcode/prepare")
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
}

#[tokio::test]
async fn private_hold_transitions_are_bound_to_an_existing_execution_and_never_rearm_it() {
    let projects = Projects::new().await;
    let private = projects.private_client();
    let profile = Uuid::new_v4();
    let plate = projects.upload(profile, Uuid::new_v4()).await;
    let post = |actor: Uuid, op: &str, job: Uuid| {
        private
            .post(format!("http://localhost/gcode/{op}"))
            .header("X-Prism3D-Profile", actor.to_string())
            .json(&json!({"request":profile, "job":job, "artifact":plate.artifact}))
            .send()
    };
    let job = Uuid::new_v4();
    assert_eq!(
        post(Uuid::new_v4(), "prepare", job).await.unwrap().status(),
        404
    );
    assert_eq!(
        post(profile, "prepare", profile).await.unwrap().status(),
        409
    );
    assert_eq!(post(profile, "original", job).await.unwrap().status(), 409);
    assert_eq!(projects.holds().await, 0);
    assert_eq!(post(profile, "activate", job).await.unwrap().status(), 409);
    assert_eq!(post(profile, "prepare", job).await.unwrap().status(), 200);
    assert_eq!(post(profile, "uncertain", job).await.unwrap().status(), 409);
    for operation in ["activate", "activate", "uncertain", "uncertain"] {
        assert_eq!(post(profile, operation, job).await.unwrap().status(), 200);
        assert_eq!(projects.holds().await, 1);
    }
    assert_eq!(post(profile, "activate", job).await.unwrap().status(), 409);
    assert_eq!(post(profile, "original", job).await.unwrap().status(), 409);
}
