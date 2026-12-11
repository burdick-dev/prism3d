//! Changing a spool through the API (#123 step 5.3): weighing it, editing it, finishing with it,
//! putting it back, deleting a mistake, and what it sits on. Each change is in its history.

use std::path::PathBuf;

use filament_service::Settings;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

const BASIC_RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";

struct Service {
    _postgres: test_support::Postgres,
    pool: PgPool,
    address: String,
    client: reqwest::Client,
}

async fn service() -> Service {
    let postgres = test_support::migrated_by_prism3d().await;
    let settings = Settings {
        database_url: postgres.url.clone(),
        bind: "127.0.0.1:0".parse().expect("address"),
        catalogue: PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../filament/tests/fixtures/ofd.json"),
        web_root: "/nonexistent/web".into(),
    };
    let (listener, router) = filament_service::start(&settings).await.expect("start");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(filament_service::serve(listener, router));
    Service {
        pool: postgres.pool.clone(),
        _postgres: postgres,
        address,
        client: reqwest::Client::new(),
    }
}

impl Service {
    async fn send(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let mut request = self
            .client
            .request(method, format!("http://{}{path}", self.address));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.expect("request");
        let status = response.status().as_u16();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    async fn get(&self, path: &str) -> Value {
        self.send(reqwest::Method::GET, path, None).await.1
    }

    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        self.send(reqwest::Method::POST, path, Some(body)).await
    }

    /// Adds one spool and answers its number.
    async fn add(&self, form: Value) -> i64 {
        let (status, body) = self.post("/api/filament/spools", form).await;
        assert_eq!(status, 201, "{body}");
        body["spools"][0]["number"].as_i64().expect("number")
    }
}

fn kinds(spool: &Value) -> Vec<String> {
    spool["history"]
        .as_array()
        .expect("history")
        .iter()
        .map(|event| event["kind"].as_str().expect("kind").to_string())
        .collect()
}

fn on_its_own_spool() -> Value {
    json!({
        "colour_id": BASIC_RED,
        "starting_weight_grams": 1000,
        "bought_as": "spool",
        "empty_spool_weight_grams": 250,
        "nfc_tag": "04:A1:B2:C3",
    })
}

#[tokio::test]
async fn weighing_takes_off_the_empty_spool_and_reaching_nothing_uses_it_up() {
    let service = service().await;
    let number = service.add(on_its_own_spool()).await;
    let path = format!("/api/filament/spools/{number}/weight");

    let (status, spool) = service.post(&path, json!({ "scale_grams": 850 })).await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["remaining_grams"], 600.0);
    assert_eq!(kinds(&spool), ["added", "weighed"]);

    let (status, refused) = service.post(&path, json!({ "scale_grams": 200 })).await;
    assert_eq!(status, 422, "{refused}");
    let (status, refused) = service
        .post(&path, json!({ "scale_grams": 900, "remaining_grams": 650 }))
        .await;
    assert_eq!(status, 422, "{refused}");

    let (status, spool) = service.post(&path, json!({ "remaining_grams": 0 })).await;
    assert_eq!(status, 200, "{spool}");
    assert!(spool["archived_at"].is_string());
    assert_eq!(kinds(&spool), ["added", "weighed", "weighed", "used_up"]);
    let released: bool = sqlx::query_scalar(
        "select released_at is not null from spool_tags where value = '04:A1:B2:C3'",
    )
    .fetch_one(&service.pool)
    .await
    .expect("tag");
    assert!(released, "using a spool up lets its tag go");

    let (status, _) = service.post(&path, json!({ "remaining_grams": 10 })).await;
    assert_eq!(
        status, 409,
        "a used up spool is put back before it is weighed"
    );
}

#[tokio::test]
async fn a_used_up_spool_leaves_my_spools_and_comes_back_with_the_weight_given() {
    let service = service().await;
    let number = service.add(on_its_own_spool()).await;
    let other = service.add(on_its_own_spool_without_tag()).await;

    let (status, spool) = service
        .post(&format!("/api/filament/spools/{number}/used-up"), json!({}))
        .await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["remaining_grams"], 0.0);
    let (status, _) = service
        .post(
            &format!("/api/filament/spools/{other}/archive"),
            json!({ "reason": "given_away" }),
        )
        .await;
    assert_eq!(status, 200);

    let shelf = service.get("/api/filament/spools").await;
    assert_eq!(shelf["counts"]["spools"], 0);
    assert_eq!(shelf["counts"]["used_up"], 2);
    let used_up = service.get("/api/filament/spools/used-up").await;
    let listed: Vec<_> = used_up["spools"]
        .as_array()
        .expect("spools")
        .iter()
        .map(|spool| (spool["number"].as_i64(), spool["reason"].clone()))
        .collect();
    assert_eq!(
        listed,
        [
            (Some(other), json!("given_away")),
            (Some(number), Value::Null)
        ]
    );

    let restore = format!("/api/filament/spools/{number}/restore");
    let (status, _) = service
        .post(&restore, json!({ "remaining_grams": 0 }))
        .await;
    assert_eq!(status, 422, "a spool put back has filament on it");
    let (status, spool) = service.post(&restore, json!({ "scale_grams": 450 })).await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["remaining_grams"], 200.0);
    assert!(spool["archived_at"].is_null());
    assert_eq!(kinds(&spool), ["added", "used_up", "restored"]);
    let linked: i64 =
        sqlx::query_scalar("select count(*) from spool_tags where released_at is null")
            .fetch_one(&service.pool)
            .await
            .expect("tags");
    assert_eq!(linked, 0, "released tags stay released");
}

fn on_its_own_spool_without_tag() -> Value {
    let mut form = on_its_own_spool();
    form["nfc_tag"] = Value::Null;
    form
}

#[tokio::test]
async fn archiving_needs_a_known_reason() {
    let service = service().await;
    let number = service.add(on_its_own_spool()).await;
    let (status, _) = service
        .post(
            &format!("/api/filament/spools/{number}/archive"),
            json!({ "reason": "lost" }),
        )
        .await;
    assert_eq!(status, 422);
    let (status, _) = service
        .post(
            "/api/filament/spools/999/archive",
            json!({ "reason": "damaged" }),
        )
        .await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn editing_records_what_changed_and_never_changes_how_it_was_bought() {
    let service = service().await;
    let number = service.add(on_its_own_spool()).await;
    let path = format!("/api/filament/spools/{number}");
    let edit = json!({
        "starting_weight_grams": 1000,
        "empty_spool_weight_grams": 240,
        "seller": "Bambu Lab store",
        "price": "24.99",
        "currency": "USD",
        "bought_as": "refill",
    });

    let (status, spool) = service
        .send(reqwest::Method::PATCH, &path, Some(edit))
        .await;

    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["bought_as"], "spool");
    assert_eq!(
        spool["holder"],
        json!({ "kind": "own", "empty_grams": 240.0 })
    );
    assert_eq!(spool["price"], "24.99");
    let edited = &spool["history"][1];
    assert_eq!(edited["kind"], "edited");
    let mut fields: Vec<_> = edited["detail"]
        .as_object()
        .expect("detail")
        .keys()
        .cloned()
        .collect();
    fields.sort();
    assert_eq!(fields, ["empty_spool_grams", "price", "seller"]);

    let (status, _) = service
        .send(
            reqwest::Method::PATCH,
            &path,
            Some(json!({ "starting_weight_grams": 0 })),
        )
        .await;
    assert_eq!(status, 422);
}

#[tokio::test]
async fn a_refill_goes_on_a_reusable_spool_and_can_move_to_another() {
    let service = service().await;
    let number = service
        .add(
            json!({ "colour_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "refill" }),
        )
        .await;
    let (status, bambu) = service
        .post(
            "/api/filament/reusable-spools",
            json!({ "name": "Bambu reusable", "empty_weight_grams": 210 }),
        )
        .await;
    assert_eq!(status, 201, "{bambu}");
    let (_, generic) = service
        .post(
            "/api/filament/reusable-spools",
            json!({ "name": "Generic", "empty_weight_grams": 180 }),
        )
        .await;
    let (status, _) = service
        .post(
            "/api/filament/reusable-spools",
            json!({ "name": " ", "empty_weight_grams": 180 }),
        )
        .await;
    assert_eq!(status, 422);
    let names: Vec<_> = service.get("/api/filament/reusable-spools").await["reusable_spools"]
        .as_array()
        .expect("types")
        .iter()
        .map(|kind| kind["name"].as_str().expect("name").to_string())
        .collect();
    assert_eq!(names, ["Bambu reusable", "Generic"]);

    let holder = format!("/api/filament/spools/{number}/holder");
    let put = |id: &Value| json!({ "reusable_spool_id": id });
    let (status, spool) = service
        .send(reqwest::Method::PUT, &holder, Some(put(&bambu["id"])))
        .await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["holder"]["name"], "Bambu reusable");
    assert_eq!(
        spool["remaining_grams"], 1000.0,
        "only the empty weight changes"
    );
    let (_, spool) = service
        .post(
            &format!("/api/filament/spools/{number}/weight"),
            json!({ "scale_grams": 1110 }),
        )
        .await;
    assert_eq!(spool["remaining_grams"], 900.0);

    let (_, spool) = service
        .send(reqwest::Method::PUT, &holder, Some(put(&generic["id"])))
        .await;
    assert_eq!(spool["holder"]["empty_grams"], 180.0);
    assert_eq!(kinds(&spool), ["added", "holder", "weighed", "holder"]);
    let (status, _) = service
        .send(
            reqwest::Method::PUT,
            &holder,
            Some(put(&json!(Uuid::new_v4()))),
        )
        .await;
    assert_eq!(status, 422);
    let (status, _) = service
        .send(
            reqwest::Method::PATCH,
            &format!("/api/filament/spools/{number}"),
            Some(json!({ "starting_weight_grams": 1000, "empty_spool_weight_grams": 100 })),
        )
        .await;
    assert_eq!(
        status, 422,
        "a reusable spool's weight is changed by moving it"
    );
}

#[tokio::test]
async fn deleting_removes_a_mistake_but_not_a_spool_that_was_used() {
    let service = service().await;
    let mistake = service.add(on_its_own_spool()).await;
    let used = service.add(on_its_own_spool_without_tag()).await;
    let delete = |number: i64| format!("/api/filament/spools/{number}");

    let (status, _) = service
        .send(reqwest::Method::DELETE, &delete(mistake), None)
        .await;
    assert_eq!(status, 204);
    let (status, _) = service
        .send(reqwest::Method::GET, &delete(mistake), None)
        .await;
    assert_eq!(status, 404);
    let left: i64 = sqlx::query_scalar("select count(*) from spool_events")
        .fetch_one(&service.pool)
        .await
        .expect("events");
    assert_eq!(left, 1, "only the other spool's history is left");

    let entry = Uuid::new_v4();
    let dryer = Uuid::new_v4();
    sqlx::query("insert into places (id, kind, name) values ($1, 'dryer', 'Sunlu')")
        .bind(dryer)
        .execute(&service.pool)
        .await
        .expect("dryer");
    sqlx::query(
        "insert into drying_entries (id, place_id, place_kind, started_at, duration_seconds, temperature_celsius) \
         values ($1, $2, 'dryer', now(), 3600, 50)",
    )
    .bind(entry)
    .bind(dryer)
    .execute(&service.pool)
    .await
    .expect("drying");
    sqlx::query(
        "insert into drying_entry_spools (drying_entry_id, spool_id) \
         select $1, id from spools where number = $2",
    )
    .bind(entry)
    .bind(used)
    .execute(&service.pool)
    .await
    .expect("dried spool");
    let (status, _) = service
        .send(reqwest::Method::DELETE, &delete(used), None)
        .await;
    assert_eq!(status, 409);
    let (status, _) = service
        .send(reqwest::Method::DELETE, &delete(mistake), None)
        .await;
    assert_eq!(status, 404);
}
