//! The fixtures supply selections at the internal boundary where the workflow
//! has already reserved storage. Only transfer tests connect to a loopback peer.
mod common;
#[cfg(unix)]
#[path = "common/plate_camera.rs"]
mod plate_camera;
#[path = "production/legacy/mod.rs"]
mod production;
#[path = "production/transfer.rs"]
mod transfer;

use axum::http::{HeaderMap, header};
use common::{App, Database};
use printer_service as printers;
use prism3d::permissions;
use prism3d_identity::sign_in;
use production::{
    Claim, Error, Format, Outcome, Plate, Requirements, Source, claim, decide, submit,
};
use serde_json::{Value, json};
use uuid::Uuid;

struct Workshop {
    db: Database,
    app: App,
    owner: Uuid,
    member: HeaderMap,
    other: HeaderMap,
    admin: HeaderMap,
}

fn headers(cookie: String) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(header::COOKIE, cookie.parse().unwrap());
    headers
}

async fn serve(db: &Database) -> App {
    serve_with(db, common::Options::default()).await
}

async fn serve_with(db: &Database, options: common::Options) -> App {
    common::serve_with(
        &db.pool,
        common::Options {
            providers: vec![common::test_provider()],
            app_routes: std::sync::Arc::new(|state, _| {
                production::routes().with_state(state.clone())
            }),
            ..options
        },
    )
    .await
}

impl Workshop {
    async fn new() -> Self {
        Self::with_options(common::Options::default()).await
    }

    async fn with_options(options: common::Options) -> Self {
        let db = common::database().await;
        let app = serve_with(&db, options).await;
        let provider = common::test_provider().id;
        let owner = common::add_profile(&db.pool, "Submitter").await;
        let member = headers(common::profile_cookie(&db.pool, provider, owner).await);
        let other = headers(common::session_cookie(&db.pool, provider).await);
        let admin = headers(common::admin_cookie(&db.pool, provider).await);
        Self {
            db,
            app,
            owner,
            member,
            other,
            admin,
        }
    }

    async fn printer(&self) -> Uuid {
        let id = Uuid::new_v4();
        sqlx::query(
            "insert into printers (id,name,address,status,job_state)
             values ($1,'Fixture',$2,'connected','standby')",
        )
        .bind(id)
        .bind(format!("http://{id}.invalid"))
        .execute(&self.db.pool)
        .await
        .unwrap();
        id
    }

    async fn group(&self, key: Uuid, plates: Vec<Plate>) -> Result<Uuid, Error> {
        submit(&self.app.state, &self.member, self.owner, key, plates).await
    }

    async fn reserve(&self, job: Claim) -> Result<bool, Error> {
        claim(&self.app.state, &self.member, job).await
    }

    async fn result(&self, job: Claim, outcome: Outcome) {
        decide(&self.db.pool, job.id, outcome, None).await.unwrap();
    }

    async fn queue(&self) -> Vec<Value> {
        let response = common::client()
            .get(format!("{}/api/production/queue", self.app.url))
            .headers(self.other.clone())
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        response.json().await.unwrap()
    }
}

/// Every text a queue row tells, however deeply a list or an object nests it.
fn texts(value: &Value) -> Vec<&str> {
    match value {
        Value::String(text) => vec![text],
        Value::Array(items) => items.iter().flat_map(texts).collect(),
        Value::Object(fields) => fields.values().flat_map(texts).collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) => Vec::new(),
    }
}

fn plate(copies: i32) -> Plate {
    Plate {
        id: Uuid::new_v4(),
        source: Source::Artifact(Uuid::new_v4()),
        original_sha256: [1; 32],
        number: None,
        copies,
        requirements: Requirements {
            format: Format::Gcode,
            model: Some("Private model".into()),
            nozzle_microns: std::num::NonZeroU32::new(400),
            materials: vec!["PLA".into()],
        },
    }
}

fn job(plate: &Plate, printer_id: Uuid) -> Claim {
    Claim {
        id: Uuid::new_v4(),
        request_id: plate.id,
        printer_id,
        replaces: None,
    }
}

#[tokio::test]
async fn grouped_receipt_survives_retries_and_restart_without_publishing_file_access() {
    let mut w = Workshop::new().await;
    let mut first = plate(4);
    first.source = Source::Revision {
        project: Uuid::new_v4(),
        revision: Uuid::new_v4(),
        snapshot: Some(Uuid::new_v4()),
    };
    first.requirements.format = Format::Sliced3mf;
    first.number = Some(6);
    let second = Plate {
        id: Uuid::new_v4(),
        number: Some(19),
        copies: 2,
        ..first.clone()
    };
    let key = Uuid::new_v4();
    let plates = vec![first.clone(), second.clone(), plate(1)];
    let (one, two) = tokio::join!(w.group(key, plates.clone()), w.group(key, plates.clone()));
    let receipt = one.unwrap();
    assert_eq!(two.unwrap(), receipt);
    w.app = serve(&w.db).await;
    assert_eq!(w.group(key, plates.clone()).await.unwrap(), receipt);
    let queue = w.queue().await;
    assert_eq!(queue.len(), 3);
    for (row, selection) in queue.iter().zip(&plates) {
        assert_eq!(
            *row,
            json!({
                "id":selection.id,"position":row["position"],"submission_id":receipt,
                "plate_number":selection.number,"priority":0,"assigned_printer":null,
                "access_hold":false,"requested":selection.copies,"unclaimed":selection.copies,
                "claimed_printers":[],"failed":0,"cancelled":0,"rejected":0,
                "completed":0,"remaining":selection.copies,"claimed":0,"needs_replacement":0
            })
        );
    }
    let next: Vec<Value> = common::client()
        .get(format!(
            "{}/api/production/queue?after={}",
            w.app.url, queue[0]["position"]
        ))
        .headers(w.admin.clone())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(next, queue[1..]);
    let mut changed = plates;
    changed[0].copies += 1;
    assert!(matches!(w.group(key, changed).await, Err(Error::Conflict)));
    // A late collision rolls back the first row and the group receipt.
    let retry = Uuid::new_v4();
    assert!(matches!(
        w.group(retry, vec![plate(1), second]).await,
        Err(Error::Conflict)
    ));
    assert_eq!(w.queue().await, queue);
    let duplicate = Plate {
        id: Uuid::new_v4(),
        ..first
    };
    assert_ne!(w.group(retry, vec![duplicate]).await.unwrap(), receipt);
    let observed: i64 = sqlx::query_scalar("select count(*) from jobs")
        .fetch_one(&w.db.pool)
        .await
        .unwrap();
    assert_eq!(observed, 0);
}

async fn legacy_submission(db: &test_support::Postgres, selection: &Plate) -> (Uuid, Uuid, Uuid) {
    let before_transfer = sqlx::migrate::Migrator::with_migrations(
        sqlx::migrate!()
            .iter()
            .filter(|m| m.version < 54)
            .cloned()
            .collect(),
    );
    before_transfer.run(&db.pool).await.unwrap();
    let owner = common::add_profile(&db.pool, "Original submitter").await;
    let key = Uuid::new_v4();
    let group: Uuid = sqlx::query_scalar(
        "insert into production_submissions(submitter,grant_version,submission_key)
         values ($1,0,$2) returning id",
    )
    .bind(owner)
    .bind(key)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    let Source::Artifact(artifact) = selection.source else {
        unreachable!()
    };
    sqlx::query(
        "insert into production_requests(id,submission_id,artifact_id,copies,requirements)
         values ($1,$2,$3,$4,$5)",
    )
    .bind(selection.id)
    .bind(group)
    .bind(artifact)
    .bind(selection.copies)
    .bind(sqlx::types::Json(&selection.requirements))
    .execute(&db.pool)
    .await
    .unwrap();
    (owner, key, group)
}

#[tokio::test]
async fn upgrading_preserves_the_original_receipt_without_trusting_a_replayed_digest() {
    let db = test_support::postgres().await;
    let selection = plate(2);
    let (owner, key, group) = legacy_submission(&db, &selection).await;
    prism3d::migrate(&db.pool).await.unwrap();
    let provider = common::test_provider();
    let member = headers(common::profile_cookie(&db.pool, provider.id, owner).await);
    let app = common::serve_with(
        &db.pool,
        common::Options {
            providers: vec![provider],
            ..Default::default()
        },
    )
    .await;
    let replay = |p| submit(&app.state, &member, owner, key, vec![p]);
    assert_eq!(replay(selection.clone()).await.unwrap(), group);
    let digest: Option<Vec<u8>> =
        sqlx::query_scalar("select original_sha256 from production_requests where id=$1")
            .bind(selection.id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(digest.is_none());
    assert!(matches!(
        replay(Plate {
            copies: 3,
            ..selection.clone()
        })
        .await,
        Err(Error::Conflict)
    ));
    assert!(matches!(
        replay(Plate {
            id: Uuid::new_v4(),
            ..selection
        })
        .await,
        Err(Error::Conflict)
    ));
}

#[tokio::test]
async fn invalid_plate_selections_never_create_work() {
    let w = Workshop::new().await;
    let key = Uuid::new_v4();
    let loose = plate(1);
    let mut packaged = plate(1);
    packaged.requirements.format = Format::Sliced3mf;
    for bad in [
        vec![],
        vec![plate(0)],
        vec![plate(-1)],
        vec![packaged.clone()],
        vec![Plate {
            number: Some(0),
            ..packaged
        }],
        vec![Plate {
            number: Some(1),
            ..loose.clone()
        }],
        vec![
            loose.clone(),
            Plate {
                id: Uuid::new_v4(),
                ..loose
            },
        ],
    ] {
        assert!(matches!(w.group(key, bad).await, Err(Error::Invalid)));
    }
    assert!(w.queue().await.is_empty());
}

#[tokio::test]
async fn forged_or_stale_sessions_cannot_read_or_submit_work() {
    let w = Workshop::new().await;
    let key = Uuid::new_v4();
    let mut guest = HeaderMap::new();
    guest.insert("x-prism3d-profile", w.owner.to_string().parse().unwrap());
    guest.insert("x-prism3d-role", "admin".parse().unwrap());
    let attempt = |who| submit(&w.app.state, who, w.owner, key, vec![plate(1)]);
    assert!(matches!(attempt(&guest).await, Err(Error::Unauthorized)));
    assert!(matches!(attempt(&w.admin).await, Err(Error::Forbidden)));
    sqlx::query("update profiles set suspended=true where id=$1")
        .bind(w.owner)
        .execute(&w.db.pool)
        .await
        .unwrap();
    assert!(matches!(attempt(&w.member).await, Err(Error::Unauthorized)));
    let url = format!("{}/api/production/queue", w.app.url);
    for denied in [guest, w.member.clone()] {
        let reply = common::client()
            .get(&url)
            .headers(denied)
            .send()
            .await
            .unwrap();
        assert_eq!(reply.status(), 401);
    }
    let write = common::client()
        .post(&url)
        .headers(w.admin.clone())
        .send()
        .await
        .unwrap();
    assert_eq!(write.status(), 405);
    assert!(w.queue().await.is_empty());
}

#[tokio::test]
async fn four_plate_copies_can_be_shared_without_overbooking_the_last_one() {
    let w = Workshop::new().await;
    let p = plate(4);
    w.group(Uuid::new_v4(), vec![p.clone()]).await.unwrap();
    let (a, b) = (w.printer().await, w.printer().await);
    let (first, second) = (job(&p, a), job(&p, b));
    let (one, two) = tokio::join!(w.reserve(first), w.reserve(second));
    assert!(one.unwrap() && two.unwrap());
    assert!(!w.reserve(first).await.unwrap());
    assert!(matches!(
        w.reserve(Claim {
            printer_id: b,
            ..first
        })
        .await,
        Err(Error::Conflict)
    ));
    let active = &w.queue().await[0];
    assert_eq!(active["claimed"], 2);
    let mut printers = [a, b];
    printers.sort();
    assert_eq!(active["claimed_printers"], json!(printers));
    for done in [first, second] {
        w.result(done, Outcome::Accepted).await;
        w.result(done, Outcome::Accepted).await;
    }
    let third = job(&p, a);
    assert!(w.reserve(third).await.unwrap());
    w.result(third, Outcome::Accepted).await;
    let (left, right) = (job(&p, a), job(&p, b));
    let last = match tokio::join!(w.reserve(left), w.reserve(right)) {
        (Ok(true), Err(Error::Conflict)) => left,
        (Err(Error::Conflict), Ok(true)) => right,
        results => panic!("expected exactly one claim: {results:?}"),
    };
    w.result(last, Outcome::Accepted).await;
    assert!(!w.reserve(last).await.unwrap());
    assert!(matches!(w.reserve(job(&p, b)).await, Err(Error::Conflict)));
    let queue = w.queue().await;
    assert_eq!(queue[0]["completed"], 4);
    assert_eq!(queue[0]["remaining"], 0);
    assert_eq!(queue[0]["unclaimed"], 0);
}

#[tokio::test]
async fn other_members_cannot_claim_and_admins_cannot_bypass_submitter_restrictions() {
    let w = Workshop::new().await;
    let (allowed, denied) = (w.printer().await, w.printer().await);
    sqlx::query("update profiles set printer_ids=array[$1::uuid] where id=$2")
        .bind(allowed)
        .bind(w.owner)
        .execute(&w.db.pool)
        .await
        .unwrap();
    let p = plate(2);
    w.group(Uuid::new_v4(), vec![p.clone()]).await.unwrap();
    let first = job(&p, allowed);
    let restricted = job(&p, denied);
    let state = &w.app.state;
    assert!(matches!(
        claim(state, &w.other, first).await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(w.reserve(restricted).await, Err(Error::Forbidden)));
    assert!(matches!(
        claim(state, &w.admin, restricted).await,
        Err(Error::Forbidden)
    ));
    assert!(claim(state, &w.admin, first).await.unwrap());
    // A new grant version holds pending demand. Reconciliation of an old job
    // is still possible and must not silently release the rest of the order.
    sqlx::query("update profiles set access_version=access_version+1 where id=$1")
        .bind(w.owner)
        .execute(&w.db.pool)
        .await
        .unwrap();
    w.result(first, Outcome::Accepted).await;
    assert!(matches!(
        w.reserve(job(&p, allowed)).await,
        Err(Error::Unauthorized)
    ));
    assert!(matches!(
        claim(state, &w.admin, job(&p, allowed)).await,
        Err(Error::Forbidden)
    ));
    let row = &w.queue().await[0];
    assert_eq!(row["access_hold"], true);
    assert_eq!(row["remaining"], 1);
    sqlx::query("delete from profiles where id=$1")
        .bind(w.owner)
        .execute(&w.db.pool)
        .await
        .unwrap();
    assert_eq!(w.queue().await[0], *row);
}

#[tokio::test]
async fn independent_requests_cannot_double_book_a_printer_or_claim_an_observed_job() {
    let w = Workshop::new().await;
    let printer = w.printer().await;
    let (a, b) = (plate(1), plate(1));
    w.group(Uuid::new_v4(), vec![a.clone(), b.clone()])
        .await
        .unwrap();
    let (left, right) = (job(&a, printer), job(&b, printer));
    let (won, lost) = match tokio::join!(w.reserve(left), w.reserve(right)) {
        (Ok(true), Err(Error::Conflict)) => (left, right),
        (Err(Error::Conflict), Ok(true)) => (right, left),
        results => panic!("expected exactly one printer reservation: {results:?}"),
    };
    w.result(won, Outcome::Cancelled).await;
    let cross = Claim {
        replaces: Some(won.id),
        ..lost
    };
    assert!(matches!(w.reserve(cross).await, Err(Error::Conflict)));
    sqlx::query("insert into jobs(id,printer_id,name) values ($1,$2,'outside.gcode')")
        .bind(Uuid::new_v4())
        .bind(printer)
        .execute(&w.db.pool)
        .await
        .unwrap();
    assert!(matches!(w.reserve(lost).await, Err(Error::Conflict)));
    sqlx::query("update jobs set ended_at=now() where printer_id=$1")
        .bind(printer)
        .execute(&w.db.pool)
        .await
        .unwrap();
    sqlx::query("update printers set status='unavailable' where id=$1")
        .bind(printer)
        .execute(&w.db.pool)
        .await
        .unwrap();
    assert!(matches!(w.reserve(lost).await, Err(Error::Conflict)));
    assert!(matches!(
        w.reserve(job(&plate(1), printer)).await,
        Err(Error::Missing)
    ));
    assert!(matches!(
        decide(&w.db.pool, lost.id, Outcome::Failed, None).await,
        Err(Error::Missing)
    ));
    for row in w.queue().await {
        assert_eq!(row["remaining"], 1);
        assert_eq!(row["claimed"], 0);
    }
}

#[tokio::test]
async fn only_explicit_replacements_reuse_failed_cancelled_or_rejected_slots() {
    let w = Workshop::new().await;
    let p = plate(1);
    w.group(Uuid::new_v4(), vec![p.clone()]).await.unwrap();
    let printer = w.printer().await;
    let mut current = job(&p, printer);
    assert!(w.reserve(current).await.unwrap());
    for outcome in [Outcome::Failed, Outcome::Cancelled, Outcome::Accepted] {
        w.result(current, outcome).await;
        if outcome == Outcome::Accepted {
            assert!(matches!(
                decide(&w.db.pool, current.id, Outcome::Rejected, Some(" ")).await,
                Err(Error::Invalid)
            ));
            decide(&w.db.pool, current.id, Outcome::Rejected, Some("warped"))
                .await
                .unwrap();
        }
        assert!(matches!(
            decide(&w.db.pool, current.id, Outcome::Accepted, None).await,
            Err(Error::Conflict)
        ));
        let row = &w.queue().await[0];
        assert_eq!(row["remaining"], 1);
        assert_eq!(row["needs_replacement"], 1);
        // A row tells numbers, flags and ids, so it has nowhere to carry the reason given.
        assert!(texts(row).iter().all(|text| Uuid::parse_str(text).is_ok()));
        assert!(matches!(
            w.reserve(job(&p, printer)).await,
            Err(Error::Conflict)
        ));
        current = Claim {
            replaces: Some(current.id),
            ..job(&p, printer)
        };
        assert!(w.reserve(current).await.unwrap());
        assert_eq!(w.queue().await[0]["needs_replacement"], 0);
    }
    w.result(current, Outcome::Accepted).await;
    let repeat = Claim {
        id: Uuid::new_v4(),
        ..current
    };
    assert!(matches!(w.reserve(repeat).await, Err(Error::Conflict)));
    let row = &w.queue().await[0];
    assert_eq!(row["remaining"], 0);
    assert_eq!(row["failed"], 1);
    assert_eq!(row["cancelled"], 1);
    assert_eq!(row["rejected"], 1);
}
