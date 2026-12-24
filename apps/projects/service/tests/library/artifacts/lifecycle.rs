use super::*;
use project_service::retention::{Change, Error, Reference, State, Target};

async fn put(api: &Api, profile: Uuid, id: Uuid, body: Value) -> Response {
    let request = axum::http::Request::put(format!("/api/projects/artifacts/{id}/retention"))
        .header("X-Prism3D-Profile", profile.to_string())
        .header("Content-Type", "application/json")
        .body(axum::body::Body::from(body.to_string()))
        .unwrap();
    let response = api.router.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, 64 * 1024).await.unwrap();
    axum::http::Response::from_parts(parts, bytes).into()
}

pub(super) async fn discard(
    api: &Api,
    profile: Uuid,
    id: Uuid,
    discarded: bool,
    expected: u16,
) -> Value {
    response_json(
        put(api, profile, id, json!({"discarded":discarded})).await,
        expected,
    )
    .await
}

pub(super) async fn retention(api: &Api, profile: Uuid, id: Uuid) -> Value {
    response_json(get(api, profile, id, "/retention").await, 200).await
}

/// Move every recorded time back instead of waiting for the fixed periods.
pub(super) async fn age(api: &Api, id: Uuid, hours: i32) {
    let queries = if api.pool().postgres().is_some() {
        [
            "update project_artifacts set unused_since=unused_since-make_interval(hours=>$2),
            discarded_at=discarded_at-make_interval(hours=>$2) where id=$1",
            "update project_production_references
            set changed_at=changed_at-make_interval(hours=>$2) where artifact_id=$1",
        ]
    } else {
        [
            "update project_artifacts
             set unused_since=strftime('%Y-%m-%dT%H:%M:%f000Z',unused_since,printf('-%d hours',$2)),
                 discarded_at=strftime('%Y-%m-%dT%H:%M:%f000Z',discarded_at,printf('-%d hours',$2))
             where id=$1",
            "update project_production_references
             set changed_at=strftime('%Y-%m-%dT%H:%M:%f000Z',changed_at,printf('-%d hours',$2))
             where artifact_id=$1",
        ]
    };
    for query in queries {
        owner_sql!(api.pool(), sqlx::query(query).bind(id).bind(hours), execute).unwrap();
    }
}

/// Whole hours left. Reading rounds down, so allow the test's own run time.
async fn hours_left(api: &Api, id: Uuid) -> i32 {
    let query = if api.pool().postgres().is_some() {
        "select ceil(extract(epoch from removes_at-now())/3600)::integer
         from project_artifact_retention where artifact_id=$1"
    } else {
        "select cast((julianday(removes_at)-julianday('now'))*24 + 0.999999 as integer)
         from project_artifact_retention where artifact_id=$1"
    };
    owner_sql!(api.pool(), sqlx::query_scalar(query).bind(id), fetch_one).unwrap()
}

pub(super) async fn listed(api: &Api, profile: Uuid) -> Vec<Value> {
    let request = axum::http::Request::get("/api/projects/artifacts")
        .header("X-Prism3D-Profile", profile.to_string())
        .body(axum::body::Body::empty())
        .unwrap();
    let response = api.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()[local::SCOPE], profile.to_string());
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let body: Value = serde_json::from_slice(&bytes).unwrap();
    body["artifacts"].as_array().unwrap().clone()
}

pub(super) struct Case {
    pub storage: Rustfs,
    pub api: Api,
    pub owner: Uuid,
    pub location: Uuid,
    upload: Uuid,
    saved: Value,
    pub id: Uuid,
}

impl Case {
    pub async fn start() -> Self {
        let storage = Rustfs::start().await;
        let config = storage.config();
        Self::start_on(storage, config).await
    }

    pub async fn start_on(storage: Rustfs, config: project_service::Config) -> Self {
        let api = Api::start(config).await;
        let owner = Uuid::new_v4();
        let location = local::location(&api, owner).await;
        let upload = Uuid::new_v4();
        let form = selection(upload, location, NAME, TOOLPATH);
        let saved = response_json(send(&api, owner, form).await, 201).await;
        Self {
            id: uuid(&saved["id"]),
            storage,
            api,
            owner,
            location,
            upload,
            saved,
        }
    }

    pub fn hold(&self) -> Reference {
        Reference {
            id: Uuid::new_v4(),
            profile: self.owner,
            target: Target::Artifact(self.id),
        }
    }

    async fn retry(&self, expected: u16) -> Value {
        let form = selection(self.upload, self.location, NAME, TOOLPATH);
        response_json(send(&self.api, self.owner, form).await, expected).await
    }

    /// Gone for every new use, before and after its bytes are removed.
    pub async fn assert_removed(&self) {
        let Self { api, owner, id, .. } = self;
        for suffix in ["", "/original", "/retention"] {
            response_json(get(api, *owner, *id, suffix).await, 404).await;
        }
        assert!(listed(api, *owner).await.is_empty());
        discard(api, *owner, *id, true, 404).await;
        discard(api, *owner, *id, false, 404).await;
        protection::pin(api, *owner, *id, json!({"pinned":true}), 404).await;
        assert!(matches!(
            self.hold().acquire(api.pool()).await,
            Err(Error::Unavailable)
        ));
        self.retry(410).await;
    }
}

#[tokio::test]
async fn an_unused_upload_lasts_thirty_days_and_a_pin_starts_it_over() {
    let case = Case::start().await;
    let (api, owner, id) = (&case.api, case.owner, case.id);
    let first = retention(api, owner, id).await;
    assert_eq!(first["state"], "unused");
    assert_eq!(first["reasons"], json!([]));
    assert!(first["removes_at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(hours_left(api, id).await, 720);

    age(api, id, 719).await;
    assert_eq!(hours_left(api, id).await, 1);
    check_original(api, owner, &case.saved, TOOLPATH).await;
    protection::pin(api, owner, id, json!({"pinned":true}), 200).await;
    age(api, id, 10_000).await;
    assert_eq!(
        retention(api, owner, id).await,
        json!({"state":"kept","reasons":["pinned"],"removes_at":null})
    );
    protection::pin(api, owner, id, json!({"pinned":false}), 200).await;
    assert_eq!(hours_left(api, id).await, 720);

    // Saving the same choice again is not another use of the file.
    age(api, id, 100).await;
    protection::pin(api, owner, id, json!({"pinned":false}), 200).await;
    assert_eq!(hours_left(api, id).await, 620);
    age(api, id, 620).await;
    case.assert_removed().await;
}

#[tokio::test]
async fn a_discard_can_be_undone_for_seven_days_and_recovery_starts_over() {
    let case = Case::start().await;
    let (api, owner, id) = (&case.api, case.owner, case.id);
    age(api, id, 700).await;
    let gone = discard(api, owner, id, true, 200).await;
    assert_eq!(gone["state"], "discarded");
    assert_eq!(hours_left(api, id).await, 168);
    age(api, id, 100).await;
    // A retry keeps the original deadline, and a delayed upload retry
    // cannot quietly bring the file back.
    discard(api, owner, id, true, 200).await;
    assert_eq!(hours_left(api, id).await, 68);
    case.retry(410).await;
    protection::pin(api, owner, id, json!({"pinned":true}), 409).await;
    assert!(matches!(
        case.hold().acquire(api.pool()).await,
        Err(Error::Unavailable)
    ));
    assert_eq!(listed(api, owner).await[0]["state"], "discarded");

    let back = discard(api, owner, id, false, 200).await;
    assert_eq!(back["state"], "unused");
    assert_eq!(hours_left(api, id).await, 720);
    assert_eq!(case.retry(200).await, case.saved);
    check_original(api, owner, &case.saved, TOOLPATH).await;
    age(api, id, 100).await;
    discard(api, owner, id, false, 200).await;
    assert_eq!(hours_left(api, id).await, 620);

    discard(api, owner, id, true, 200).await;
    age(api, id, 168).await;
    case.assert_removed().await;
}

#[tokio::test]
async fn a_print_that_needs_the_file_overrides_expiry_and_discard() {
    let case = Case::start().await;
    let (api, owner, id) = (&case.api, case.owner, case.id);
    let pool = api.pool();
    let hold = case.hold();
    hold.acquire(pool).await.unwrap();
    for (change, reason) in [
        (None, "print"),
        (Some(Change::Start), "print"),
        (Some(Change::Uncertain), "unconfirmed_print"),
    ] {
        if let Some(change) = change {
            hold.apply(pool, change).await.unwrap();
        }
        age(api, id, 10_000).await;
        assert_eq!(
            retention(api, owner, id).await,
            json!({"state":"kept","reasons":[reason],"removes_at":null})
        );
        discard(api, owner, id, true, 409).await;
    }
    // The clock starts when the print lets go, not when the file arrived.
    hold.apply(pool, Change::Reconciled).await.unwrap();
    assert_eq!(hours_left(api, id).await, 720);

    // A print recorded late still protects a file that was since discarded.
    discard(api, owner, id, true, 200).await;
    age(api, id, 10_000).await;
    assert_eq!(
        hold.apply(pool, Change::PrintRecorded).await.unwrap(),
        State::Printed
    );
    assert_eq!(
        retention(api, owner, id).await,
        json!({"state":"kept","reasons":["recorded_print"],"removes_at":null})
    );
    check_original(api, owner, &case.saved, TOOLPATH).await;
}

#[tokio::test]
async fn a_discard_waits_for_a_hold_being_taken_and_then_refuses() {
    let case = Case::start().await;
    let (api, owner, id) = (&case.api, case.owner, case.id);
    let insert = "insert into project_production_references(id,profile_id,artifact_id)
                  values ($1,$2,$3)";
    let Some(pool) = api.pool().postgres() else {
        let mut tx = api
            .pool()
            .sqlite()
            .unwrap()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .unwrap();
        sqlx::query(insert)
            .bind(Uuid::new_v4())
            .bind(owner)
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
        discard(api, owner, id, true, 500).await;
        tx.commit().await.unwrap();
        discard(api, owner, id, true, 409).await;
        assert_eq!(retention(api, owner, id).await["reasons"], json!(["print"]));
        return;
    };
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("select id from project_artifacts where id=$1 for share")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap();
    let (_, ()) = tokio::join!(discard(api, owner, id, true, 409), async {
        wait_for_lock(pool).await;
        sqlx::query(insert)
            .bind(Uuid::new_v4())
            .bind(owner)
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    });
    assert_eq!(retention(api, owner, id).await["reasons"], json!(["print"]));
}

#[tokio::test]
async fn a_hold_waits_for_a_discard_and_then_refuses() {
    let case = Case::start().await;
    let api = &case.api;
    let hold = case.hold();
    let update = "update project_artifacts set discarded_at=unused_since where id=$1";
    let Some(pool) = api.pool().postgres() else {
        let mut tx = api
            .pool()
            .sqlite()
            .unwrap()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .unwrap();
        sqlx::query(update)
            .bind(case.id)
            .execute(&mut *tx)
            .await
            .unwrap();
        let error = hold
            .acquire(api.pool())
            .await
            .expect_err("a hold cannot bypass an unfinished discard");
        let Error::Database(error) = error else {
            panic!("expected SQLite lock refusal, got {error}")
        };
        assert_eq!(
            error.as_database_error().unwrap().code().as_deref(),
            Some("5")
        );
        tx.commit().await.unwrap();
        assert!(matches!(
            hold.acquire(api.pool()).await,
            Err(Error::Unavailable)
        ));
        return;
    };
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(update)
        .bind(case.id)
        .execute(&mut *tx)
        .await
        .unwrap();
    let (result, ()) = tokio::join!(hold.acquire(api.pool()), async {
        wait_for_lock(pool).await;
        tx.commit().await.unwrap();
    });
    assert!(matches!(result, Err(Error::Unavailable)));
}

pub(super) async fn wait_for_lock(pool: &sqlx::PgPool) {
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "select exists (select from pg_stat_activity where datname=current_database()
                   and wait_event_type='Lock' and cardinality(pg_blocking_pids(pid)) > 0)",
            )
            .fetch_one(pool)
            .await
            .unwrap();
            if waiting {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the second change should wait for the first");
}

#[tokio::test]
async fn the_list_is_private_to_the_uploader_even_from_an_admin() {
    let case = Case::start().await;
    let (api, owner, id) = (&case.api, case.owner, case.id);
    let other = Uuid::new_v4();
    let form = selection(Uuid::new_v4(), case.location, "theirs.gcode", TOOLPATH);
    let theirs = response_json(send(api, other, form).await, 201).await;
    let mine = listed(api, owner).await;
    assert_eq!(mine.len(), 1);
    for (key, value) in case.saved.as_object().unwrap() {
        assert_eq!(&mine[0][key], value);
    }
    assert_eq!(mine[0]["state"], "unused");
    assert!(mine[0]["uploaded_at"].as_str().unwrap().ends_with('Z'));
    assert_eq!(listed(api, other).await[0]["id"], theirs["id"]);
    let path = format!("/api/projects/artifacts/{id}/retention");
    assert_hidden_from_admin(api, other, &path).await;
    discard(api, other, id, true, 404).await;
    assert_eq!(retention(api, owner, id).await["state"], "unused");
    for body in [json!({}), json!({"discarded":true,"now":true})] {
        response_json(put(api, owner, id, body).await, 422).await;
    }
}
