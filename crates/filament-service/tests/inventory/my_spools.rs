//! Reading your spools back through the API: the list grouped by filament, and one spool by its
//! code, against a disposable Postgres and the test catalog.

use filament_service::Settings;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;

/// Colors in the test catalog.
const BASIC_RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";
const BASIC_JADE: &str = "0f6c2f6e-0001-4000-8000-000000000002";
const PETG_ORANGE: &str = "0f6c2f6e-0001-4000-8000-000000000005";

struct Service {
    _postgres: test_support::Postgres,
    pool: PgPool,
    address: String,
    client: reqwest::Client,
}

async fn service() -> Service {
    let postgres = test_support::migrated_by_prism3d().await;
    let settings = Settings {
        mode: filament_service::Mode::Bundled,
        database_url: postgres.url.clone(),
        public_url: "https://prism3d.example".into(),
        bind: "127.0.0.1:0".parse().expect("address"),
        catalog: test_support::catalog().to_path_buf(),
        web_root: "/nonexistent/web".into(),
        tailscale_api: filament_service::DEFAULT_TAILSCALE_API.into(),
    };
    let (listener, router) = filament_service::start(&settings).await.expect("start");
    let address = listener.local_addr().expect("address").to_string();
    tokio::spawn(filament_service::serve(listener, router));
    Service {
        pool: postgres.pool.clone(),
        _postgres: postgres,
        address,
        client: crate::support::workshop_client("member"),
    }
}

impl Service {
    async fn get(&self, path: &str) -> (u16, Value) {
        let response = self
            .client
            .get(format!("http://{}{path}", self.address))
            .send()
            .await
            .expect("request");
        let status = response.status().as_u16();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    /// Adds spools of `color` and answers their codes.
    /// The code of the spool added `nth`, from 1.
    async fn code(&self, nth: i64) -> String {
        sqlx::query_scalar("select code from spools where number = $1")
            .bind(nth)
            .fetch_one(&self.pool)
            .await
            .expect("code")
    }

    async fn add(&self, form: Value) -> Vec<String> {
        let response = self
            .client
            .post(format!("http://{}/api/filament/spools", self.address))
            .json(&form)
            .send()
            .await
            .expect("request");
        assert_eq!(response.status(), 201);
        let body: Value = response.json().await.expect("json");
        body["spools"]
            .as_array()
            .expect("spools")
            .iter()
            .map(|spool| spool["code"].as_str().expect("code").to_string())
            .collect()
    }

    /// Adds a place of `kind` named `name` and answers its code.
    async fn place(&self, kind: &str, name: &str) -> String {
        if kind == "external" {
            let printer: uuid::Uuid = sqlx::query_scalar(
                "insert into printers (id, name) values (gen_random_uuid(), $1) returning id",
            )
            .bind(name)
            .fetch_one(&self.pool)
            .await
            .expect("printer");
            let (_, slot) = self
                .get(&format!("/api/filament/printer-slot?printer={printer}"))
                .await;
            return slot["place"]["code"].as_str().unwrap().to_string();
        }
        sqlx::query_scalar(
            "insert into places (id, kind, name, column_count, row_count) values \
             (gen_random_uuid(), $1, $2, case when $1 in ('shelf', 'cabinet') then 1 end, \
              case when $1 in ('shelf', 'cabinet') then 1 end) returning code",
        )
        .bind(kind)
        .bind(name)
        .fetch_one(&self.pool)
        .await
        .expect("place")
    }

    async fn sql(&self, statement: &'static str) {
        sqlx::query(statement)
            .execute(&self.pool)
            .await
            .expect("statement");
    }
}

fn spool(color: &str, place: Option<String>) -> Value {
    json!({
        "color_id": color,
        "starting_weight_grams": 1000,
        "bought_as": "spool",
        "place": place,
    })
}

#[tokio::test]
async fn my_spools_are_grouped_by_filament_and_counted() {
    let service = service().await;
    let printer = service.place("external", "H2D Workshop").await;
    let dryer = service.place("dryer", "Sunlu dryer").await;
    service.add(spool(PETG_ORANGE, None)).await;
    service.add(spool(BASIC_JADE, Some(printer))).await;
    service.add(spool(BASIC_RED, Some(dryer))).await;
    service.add(spool(BASIC_RED, None)).await;
    service
        .sql("update spools set remaining_weight_grams = 200 where number = 3")
        .await;
    service
        .sql("update spools set remaining_weight_grams = 0, archived_at = now() where number = 4")
        .await;

    let (status, shelf) = service.get("/api/filament/spools").await;

    assert_eq!(status, 200);
    assert_eq!(
        shelf["counts"],
        json!({"spools": 3, "in_printers": 1, "drying": 1, "running_low": 1, "used_up": 1, "on_order": 0})
    );
    let groups = shelf["groups"].as_array().expect("groups");
    let names: Vec<_> = groups
        .iter()
        .map(|group| {
            let filament = &group["filament"];
            format!("{} {}", filament["brand"], filament["name"]).replace('"', "")
        })
        .collect();
    assert_eq!(names, ["Bambu Lab PLA Basic", "Prusament PETG"]);
    let basic: Vec<_> = groups[0]["spools"]
        .as_array()
        .expect("spools")
        .iter()
        .map(|spool| (spool["code"].clone(), spool["color"]["name"].clone()))
        .collect();
    assert_eq!(
        basic,
        [
            (json!(service.code(2).await), json!("Jade White")),
            (json!(service.code(3).await), json!("Red"))
        ]
    );
    let red = &groups[0]["spools"][1];
    assert_eq!(red["place"]["name"], "Sunlu dryer");
    assert_eq!(red["remaining_grams"], 200.0);
    assert_eq!(red["running_low"], true);
    assert!(shelf["attribution"].is_string());
}

#[tokio::test]
async fn a_spool_whose_color_the_catalog_lacks_keeps_it_and_shows_it_unavailable() {
    // Such as a spool added from a newer catalog before a rollback (ADR 0018).
    let service = service().await;
    let lacking = "9f1c0d6e-0001-4000-8000-0000000000ff";
    service
        .sql(
            "insert into spools (id, catalog_id, starting_weight_grams, remaining_weight_grams, \
             bought_as) values (gen_random_uuid(), '9f1c0d6e-0001-4000-8000-0000000000ff', \
             1000, 1000, 'spool')",
        )
        .await;

    let (_, shelf) = service.get("/api/filament/spools").await;
    assert_eq!(shelf["groups"][0]["filament"], Value::Null);
    assert_eq!(shelf["groups"][0]["spools"][0]["color"], Value::Null);
    assert_eq!(shelf["counts"]["spools"], 1);

    let first = format!("/api/filament/spools/{}", service.code(1).await);
    let (status, one) = service.get(&first).await;
    assert_eq!(status, 200);
    assert_eq!(
        (&one["color"], &one["filament"]),
        (&Value::Null, &Value::Null)
    );
    let (status, _) = service
        .get(&format!("/api/filament/catalog/colors/{lacking}"))
        .await;
    assert_eq!(status, 404);

    // Nothing rewrote or dropped its reference.
    let kept: String = sqlx::query_scalar("select catalog_id::text from spools where number = 1")
        .fetch_one(&service.pool)
        .await
        .expect("spool");
    assert_eq!(kept, lacking);
}

#[tokio::test]
async fn my_spools_lists_where_and_in_which_order_each_spool_was_purchased() {
    let service = service().await;
    service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "spool",
            "seller": "Polymaker",
            "order_number": "112-4471",
        }))
        .await;
    service.add(spool(BASIC_JADE, None)).await;

    let (_, shelf) = service.get("/api/filament/spools").await;

    let spools: Vec<&Value> = shelf["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|group| group["spools"].as_array().unwrap())
        .collect();
    let red = spools
        .iter()
        .find(|spool| spool["color"]["name"] == "Red")
        .unwrap();
    let jade = spools
        .iter()
        .find(|spool| spool["color"]["name"] == "Jade White")
        .unwrap();
    assert_eq!(red["seller"], "Polymaker");
    assert_eq!(red["order_number"], "112-4471");
    assert_eq!(jade["seller"], Value::Null);
    assert_eq!(jade["order_number"], Value::Null);
}

#[tokio::test]
async fn one_spool_opens_by_its_code_with_everything_bought() {
    let service = service().await;
    let shelf = service.place("shelf", "Shelf A").await;
    let codes = service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "spool",
            "empty_spool_weight_grams": 145,
            "place": shelf,
            "price": 24.99,
            "currency": "USD",
            "seller": "Polymaker",
            "bought_on": "2026-12-01",
            "lot": "PM2411-07",
        }))
        .await;

    let (status, one) = service
        .get(&format!("/api/filament/spools/{}", codes[0]))
        .await;

    assert_eq!(status, 200);
    assert_eq!(one["color"]["name"], "Red");
    assert_eq!(one["filament"]["name"], "PLA Basic");
    assert_eq!(one["filament"]["density"], 1.26);
    assert_eq!(one["place"]["name"], "Shelf A");
    assert_eq!(
        one["holder"],
        json!({ "kind": "own", "empty_grams": 145.0 })
    );
    assert_eq!(one["history"][0]["kind"], "added");
    assert_eq!(one["price"], "24.99");
    assert_eq!(one["currency"], "USD");
    assert_eq!(one["bought_on"], "2026-12-01");
    assert_eq!(one["lot"], "PM2411-07");
    assert_eq!(one["archived_at"], Value::Null);
}

#[tokio::test]
async fn a_used_up_spool_still_opens_and_an_unknown_code_does_not() {
    let service = service().await;
    service.add(spool(BASIC_RED, None)).await;
    service
        .sql("update spools set remaining_weight_grams = 0, archived_at = now() where number = 1")
        .await;

    let first = format!("/api/filament/spools/{}", service.code(1).await);
    let (status, one) = service.get(&first).await;
    assert_eq!(status, 200);
    assert!(one["archived_at"].is_string());

    let (status, _) = service.get("/api/filament/spools/00000").await;
    assert_eq!(status, 404);
}
