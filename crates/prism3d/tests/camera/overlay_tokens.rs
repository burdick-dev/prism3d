//! Exercise the admin surface independently of the bearer-only viewer.
use super::*;
use crate::machines_sql;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use sqlx::Row;

fn endpoint(app: &App) -> String {
    format!("{}/api/printers/overlay-tokens", app.url)
}

async fn draft(app: &App, printer: Uuid) -> Value {
    json!({
        "revision": listed(app).await["overlay_revision"],
        "printer_id": printer, "label": "  Studio  ", "fields": ["progress", "left"],
        "video": false, "lifetime_hours": 24
    })
}

async fn create(app: &App, body: &Value) -> (Uuid, String) {
    let response = common::client()
        .post(endpoint(app))
        .json(body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 201);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let created: Value = response.json().await.unwrap();
    assert_eq!(created.as_object().unwrap().len(), 2);
    let id = created["id"].as_str().unwrap().parse().unwrap();
    let token = created["token"].as_str().unwrap().to_owned();
    assert_eq!(URL_SAFE_NO_PAD.decode(&token).unwrap().len(), 32);
    (id, token)
}

async fn tokens(app: &App) -> Value {
    let response = reqwest::get(endpoint(app)).await.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let list: Value = response.json().await.unwrap();
    assert_eq!(list.as_object().unwrap().len(), 1);
    list["tokens"].clone()
}

async fn revoke(app: &App, id: Uuid) -> u16 {
    common::client()
        .delete(format!("{}/{id}", endpoint(app)))
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

#[tokio::test]
async fn the_secret_is_returned_once_and_only_its_digest_is_saved() {
    let log = camera_log();
    let db = common::database().await;
    let (app, printer) = workshop(&db, "http://live.test/stream").await;
    assert_eq!(tokens(&app).await, json!([]));
    let start = log.0.lock().unwrap().len();
    let (id, secret) = create(&app, &draft(&app, printer).await).await;
    let (digest, leaked): (Vec<u8>, bool) = machines_sql!(
        &db.pool,
        |pg| {
            let (digest, stored): (Vec<u8>, String) = sqlx::query_as(
                "select token_hash, to_jsonb(t)::text from overlay_tokens t where id = $1",
            )
            .bind(id)
            .fetch_one(pg)
            .await
            .unwrap();
            (digest, stored.contains(&secret))
        },
        |sqlite| {
            let row = sqlx::query("select * from overlay_tokens where id = $1")
                .bind(id)
                .fetch_one(sqlite)
                .await
                .unwrap();
            // SQLite cannot put BLOBs into a JSON object. Inspect the bytes of
            // every stored column, including any future columns.
            let leaked = (0..row.len()).any(|column| {
                row.get_unchecked::<Option<Vec<u8>>, _>(column)
                    .is_some_and(|bytes| {
                        bytes
                            .windows(secret.len())
                            .any(|part| part == secret.as_bytes())
                    })
            });
            (row.get("token_hash"), leaked)
        }
    );
    assert_eq!(digest, Sha256::digest(secret.as_bytes()).to_vec());
    assert!(!leaked);

    let mut video = draft(&app, printer).await;
    video["label"] = json!("Video");
    video["fields"] = json!([]);
    video["video"] = json!(true);
    let (other_id, other_secret) = create(&app, &video).await;
    assert_ne!(id, other_id);
    assert!(secret != other_secret);
    let list = tokens(&app).await;
    assert!(!list.to_string().contains(&secret)); // allow-text-assert: proves the token's secret is absent from the listing
    assert!(!list.to_string().contains(&other_secret)); // allow-text-assert: proves the token's secret is absent from the listing
    assert_eq!(
        list,
        json!([
            {"id":other_id, "printer_id":printer, "label":"Video", "fields":[],
             "video":true, "expires_at":list[0]["expires_at"], "revoked":false},
            {"id":id, "printer_id":printer, "label":"Studio", "fields":["progress","left"],
             "video":false, "expires_at":list[1]["expires_at"], "revoked":false}
        ])
    );
    assert_eq!(revoke(&app, id).await, 204);
    assert_eq!(revoke(&app, id).await, 204);
    assert_eq!(revoke(&app, Uuid::new_v4()).await, 404);
    let mut expected = list;
    expected[1]["revoked"] = json!(true);
    assert_eq!(tokens(&app).await, expected);
    let logged = String::from_utf8(log.0.lock().unwrap()[start..].to_vec()).unwrap();
    assert!(!logged.contains(&secret));
    assert!(!logged.contains(&other_secret));
}

#[tokio::test]
async fn each_preset_expires_in_the_requested_number_of_hours() {
    let db = common::database().await;
    let (app, printer) = workshop(&db, "http://live.test/stream").await;
    let mut body = draft(&app, printer).await;
    body["label"] = json!("é".repeat(60));
    body["fields"] = json!([
        "name", "model", "status", "file", "progress", "layers", "left", "nozzle", "bed", "chamber"
    ]);
    for hours in [1, 24, 720, 8760] {
        body["lifetime_hours"] = json!(hours);
        let (id, _) = create(&app, &body).await;
        let created = machines_sql!(
            &db.pool,
            sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
                "select created_at from overlay_tokens where id = $1"
            )
            .bind(id),
            fetch_one
        )
        .unwrap();
        let created =
            created.timestamp() as f64 + f64::from(created.timestamp_subsec_micros()) / 1e6;
        let latest = &tokens(&app).await[0];
        assert_eq!(latest["id"], json!(id));
        assert_eq!(latest["fields"], body["fields"]);
        assert_eq!(latest["label"], body["label"]);
        let expires = latest["expires_at"].as_f64().unwrap();
        assert!((expires - created - f64::from(hours * 3600)).abs() < 0.001);
    }
}

#[tokio::test]
async fn guests_and_members_cannot_inspect_issue_or_revoke_grants() {
    let db = common::database().await;
    let (app, printer) = workshop(&db, "http://live.test/stream").await;
    let body = draft(&app, printer).await;
    let (id, _) = create(&app, &body).await;
    let before = tokens(&app).await;
    let member = common::session_cookie(&db.host_pool, common::test_provider().id).await;
    let client = common::client();
    let url = endpoint(&app);
    for (cookie, status) in [("unrelated=guest", 401), (member.as_str(), 403)] {
        for request in [
            client.get(&url),
            client.post(&url).json(&body),
            client.delete(format!("{url}/{id}")),
        ] {
            let response = request.header("Cookie", cookie).send().await.unwrap();
            assert_eq!(response.status().as_u16(), status);
            assert!(response.bytes().await.unwrap().is_empty());
        }
    }
    assert_eq!(tokens(&app).await, before);
}

#[tokio::test]
async fn invalid_scopes_labels_and_lifetimes_are_refused_without_echoing_input() {
    let db = common::database().await;
    let (app, printer) = workshop(&db, "http://live.test/stream").await;
    assert_eq!(
        edit(&app, printer, json!({"forget_camera":true}))
            .await
            .status(),
        204
    );
    let url = endpoint(&app);
    let client = common::client();
    for (field, invalid) in [
        ("label", json!("   ")),
        ("label", json!("é".repeat(61))),
        ("label", json!("private-input\u{0}")),
        ("fields", json!([])),
        ("fields", json!(["name", "file", "name"])),
        ("fields", json!(["progress", "private-input"])),
        ("fields", json!(["address"])),
        ("fields", json!(["Name"])),
        ("video", json!(true)),
        ("video", json!("private-input")),
        ("lifetime_hours", json!(0)),
        ("lifetime_hours", json!(2)),
        ("lifetime_hours", json!(8761)),
        ("printer_id", json!("private-input")),
        ("private-input", json!(true)),
    ] {
        let mut body = draft(&app, printer).await;
        body[field] = invalid;
        let response = client.post(&url).json(&body).send().await.unwrap();
        assert_eq!(response.status(), 422, "{field}");
        assert!(!response.text().await.unwrap().contains("private-input")); // allow-text-assert: proves the refused input is absent from the answer
    }
    let invalid = client
        .delete(format!("{url}/private-input"))
        .send()
        .await
        .unwrap();
    assert_eq!(invalid.status(), 400);
    assert!(invalid.bytes().await.unwrap().is_empty());
    assert_eq!(tokens(&app).await, json!([]));
}

pub(super) async fn private_printer(db: &common::Database) -> Uuid {
    let profile = common::add_profile(&db.host_pool, "Private owner").await;
    let (account, revision, printer) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    machines_sql!(&db.pool, |pool| {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query(
            "insert into prusa_accounts (profile_id, id, name, subject_hash, revision)
             values ($1, $2, 'Private', $3, $4)",
        )
        .bind(profile)
        .bind(account)
        .bind(vec![0u8; 32])
        .bind(revision)
        .execute(&mut *tx)
        .await
        .unwrap();
        sqlx::query(
            "insert into prusa_printers
                 (profile_id, account_id, verified_revision, id, provider_id, organization_id, name)
             values ($1, $2, $3, $4, 'one', '', 'Private printer')",
        )
        .bind(profile)
        .bind(account)
        .bind(revision)
        .bind(printer)
        .execute(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
    });
    printer
}

pub(super) async fn unsaved_printer(db: &common::Database) -> Uuid {
    let id = Uuid::new_v4();
    machines_sql!(
        &db.pool,
        sqlx::query("insert into printers (id, name) values ($1, 'Unsaved')").bind(id),
        execute
    )
    .unwrap();
    id
}

#[tokio::test]
async fn only_saved_shared_printers_can_be_selected() {
    let (db, app) = common::serve_with_database().await;
    let unsaved = unsaved_printer(&db).await;
    for id in [unsaved, private_printer(&db).await, Uuid::new_v4()] {
        let response = common::client()
            .post(endpoint(&app))
            .json(
                &json!({"printer_id":id,"revision":vec![Uuid::nil(); 4],"video":false,
                "fields":["name"],"label":"Unavailable","lifetime_hours":1}),
            )
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 404);
        assert!(response.bytes().await.unwrap().is_empty());
    }
    assert_eq!(tokens(&app).await, json!([]));
}

#[tokio::test]
async fn a_grant_cannot_cross_a_connection_change_while_it_is_being_created() {
    let db = common::database().await;
    let (app, printer) = workshop(&db, "http://live.test/stream").await;
    let issue = common::client()
        .post(endpoint(&app))
        .json(&draft(&app, printer).await)
        .send();
    let result = within(Duration::from_secs(5), async {
        match &db.pool {
            printer_service::database::Pool::Postgres(pool) => {
                let mut edit = pool.begin().await.unwrap();
                sqlx::query("lock table overlay_tokens in exclusive mode")
                    .execute(&mut *edit)
                    .await
                    .unwrap();
                tokio::join!(issue, replace_behind_pg_lock(edit, printer)).0
            }
            printer_service::database::Pool::Sqlite(pool) => {
                let mut edit = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
                let replace = async {
                    // The handler reads the old connection before taking the Host write fence.
                    wait_for_admin_write(&db.host_pool).await;
                    sqlx::query("update printers set connection_revision = $2 where id = $1")
                        .bind(printer)
                        .bind(Uuid::new_v4())
                        .execute(&mut *edit)
                        .await
                        .unwrap();
                    edit.commit().await.unwrap();
                };
                tokio::join!(issue, replace).0
            }
        }
    })
    .await;
    let response = result.unwrap();
    assert_eq!(response.status(), 409);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"error": "printer_changed"})
    );
    assert_eq!(tokens(&app).await, json!([]));
}

async fn replace_behind_pg_lock(mut edit: sqlx::PgTransaction<'_>, printer: Uuid) {
    while !sqlx::query_scalar::<_, bool>(
        "select exists(select from pg_locks
            where database = (select oid from pg_database where datname = current_database())
              and relation = 'overlay_tokens'::regclass and not granted
              and pg_backend_pid() = any(pg_blocking_pids(pid)))",
    )
    .fetch_one(&mut *edit)
    .await
    .unwrap()
    {
        tokio::task::yield_now().await;
    }
    sqlx::query("update printers set connection_revision = $2 where id = $1")
        .bind(printer)
        .bind(Uuid::new_v4())
        .execute(&mut *edit)
        .await
        .unwrap();
    edit.commit().await.unwrap();
}

#[tokio::test]
async fn replacement_revokes_old_grants_and_removal_deletes_them() {
    let db = common::database().await;
    let (app, printer) = workshop(&db, "http://live.test/stream").await;
    let (old, _) = create(&app, &draft(&app, printer).await).await;
    machines_sql!(
        &db.pool,
        sqlx::query("update printers set connection_revision = $2 where id = $1")
            .bind(printer)
            .bind(Uuid::new_v4()),
        execute
    )
    .unwrap();
    let (new, _) = create(&app, &draft(&app, printer).await).await;
    let list = tokens(&app).await;
    assert_eq!(list[0]["id"], json!(new));
    assert_eq!(list[0]["revoked"], false);
    assert_eq!(list[1]["id"], json!(old));
    assert_eq!(list[1]["revoked"], true);
    let deleted = common::client()
        .delete(format!("{}/api/printers/{printer}", app.url))
        .send()
        .await
        .unwrap();
    assert_eq!(deleted.status(), 204);
    assert_eq!(tokens(&app).await, json!([]));
    let remaining: i64 = machines_sql!(
        &db.pool,
        sqlx::query_scalar("select count(*) from overlay_tokens"),
        fetch_one
    )
    .unwrap();
    assert_eq!(remaining, 0);
}
