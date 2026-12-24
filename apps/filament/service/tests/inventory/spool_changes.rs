//! Changing a spool through the API (#123 step 5.3): weighing it, editing it, finishing with it,
//! putting it back, deleting a mistake, and what it sits on. Each change is in its history.

use crate::support;

use chrono::{DateTime, TimeZone, Utc};
use filament_service::Database;
use serde_json::Value;
use serde_json::json;
use support::BASIC_RED;
use support::kinds;
use support::service;
use uuid::Uuid;

fn on_its_own_spool() -> Value {
    json!({
        "color_id": BASIC_RED,
        "starting_weight_grams": 1000,
        "bought_as": "spool",
        "empty_spool_weight_grams": 250,
        "nfc_tag": "04:A1:B2:C3",
    })
}

#[tokio::test]
async fn weighing_takes_off_the_empty_spool_and_reaching_nothing_uses_it_up() {
    let service = service().await;
    let code = service.add(on_its_own_spool()).await;
    let path = format!("/api/filament/spools/{code}/weight");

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
    let archived: DateTime<Utc> =
        serde_json::from_value(spool["archived_at"].clone()).expect("archive time");
    assert_eq!(kinds(&spool), ["added", "weighed", "weighed", "used_up"]);
    let released: Option<DateTime<Utc>> = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select released_at from spool_tags where value = '04:A1:B2:C3'"),
        fetch_one
    )
    .expect("tag");
    assert_eq!(
        released,
        Some(archived),
        "using a spool up releases its tag at the same instant"
    );

    let (status, _) = service.post(&path, json!({ "remaining_grams": 10 })).await;
    assert_eq!(
        status, 409,
        "a used up spool is put back before it is weighed"
    );
}

#[tokio::test]
async fn a_failed_history_write_rolls_back_the_weight_and_only_contention_invites_a_retry() {
    let service = service().await;
    let code = service.add(on_its_own_spool()).await;
    let path = format!("/api/filament/spools/{code}");
    let weight = format!("{path}/weight");

    install_history_failure(&service.pool).await;

    let retry = "Another change to the same spools was happening. Try again.";
    let internal = "The filament service could not reach its database.";
    let failures: &[(&str, u16, &str)] = match &service.pool {
        Database::Postgres(_) => &[
            ("40P01", 409, retry),
            ("40001", 409, retry),
            ("23505", 500, internal),
        ],
        Database::Sqlite(_) => &[("abort", 500, internal)],
    };
    for &(state, status, message) in failures {
        crate::owner_sql!(
            &service.pool,
            sqlx::query("insert into history_failure values ($1)").bind(state),
            execute
        )
        .unwrap();
        let response = service
            .post(&weight, json!({ "remaining_grams": 600 }))
            .await;
        assert_eq!(response, (status, json!({ "error": message })), "{state}");
        let unchanged = service.get(&path).await;
        assert_eq!(unchanged["remaining_grams"], 1000.0);
        assert_eq!(kinds(&unchanged), ["added"]);
        crate::owner_sql!(
            &service.pool,
            sqlx::query("delete from history_failure"),
            execute
        )
        .unwrap();
    }

    let (status, spool) = service
        .post(&weight, json!({ "remaining_grams": 600 }))
        .await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["remaining_grams"], 600.0);
    assert_eq!(kinds(&spool), ["added", "weighed"]);
}

async fn install_history_failure(database: &Database) {
    crate::owner_sql!(
        database,
        sqlx::query("create table history_failure (code text not null)"),
        execute
    )
    .unwrap();
    // PostgreSQL can inject its retryable SQLSTATEs. SQLite's trigger injects only an
    // ordinary write failure; a trigger cannot manufacture writer contention.
    match database {
        Database::Postgres(pool) => {
            sqlx::raw_sql(
                "create function check_history() returns trigger language plpgsql as $$
                 declare failure text;
                 begin
                     select code into failure from history_failure;
                     if found then
                         raise exception 'private database detail' using errcode = failure;
                     end if;
                     return new;
                 end; $$;
                 create trigger check_history before insert on spool_events
                     for each row execute function check_history();",
            )
            .execute(pool)
            .await
            .expect("install history failure fixture");
        }
        Database::Sqlite(pool) => {
            sqlx::query(
                "create trigger check_history before insert on spool_events
                 when exists (select 1 from history_failure)
                 begin select raise(abort, 'private database detail'); end",
            )
            .execute(pool)
            .await
            .expect("install history failure fixture");
        }
    }
}

#[tokio::test]
async fn a_used_up_spool_leaves_my_spools_and_comes_back_with_the_weight_given() {
    let service = service().await;
    let code = service.add(on_its_own_spool()).await;
    let other = service.add(on_its_own_spool_without_tag()).await;

    let (status, spool) = service
        .post(&format!("/api/filament/spools/{code}/used-up"), json!({}))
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
        .map(|spool| {
            (
                spool["code"].as_str().map(str::to_string),
                spool["reason"].clone(),
            )
        })
        .collect();
    assert_eq!(
        listed,
        [
            (Some(other.clone()), json!("given_away")),
            (Some(code.clone()), Value::Null)
        ]
    );

    let restore = format!("/api/filament/spools/{code}/restore");
    let (status, _) = service
        .post(&restore, json!({ "remaining_grams": 0 }))
        .await;
    assert_eq!(status, 422, "a spool put back has filament on it");
    let (status, spool) = service.post(&restore, json!({ "scale_grams": 450 })).await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["remaining_grams"], 200.0);
    assert!(spool["archived_at"].is_null());
    assert_eq!(kinds(&spool), ["added", "used_up", "restored"]);
    let linked: i64 = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select count(*) from spool_tags where released_at is null"),
        fetch_one
    )
    .expect("tags");
    assert_eq!(linked, 0, "released tags stay released");
}

fn on_its_own_spool_without_tag() -> Value {
    let mut form = on_its_own_spool();
    form["nfc_tag"] = Value::Null;
    form
}

#[tokio::test]
async fn the_used_up_list_says_where_and_in_which_order_each_spool_was_purchased() {
    let service = service().await;
    let mut form = on_its_own_spool_without_tag();
    form["seller"] = json!("Polymaker");
    form["order_number"] = json!("112-4471");
    let code = service.add(form).await;
    let (status, _) = service
        .post(&format!("/api/filament/spools/{code}/used-up"), json!({}))
        .await;
    assert_eq!(status, 200);

    let used_up = service.get("/api/filament/spools/used-up").await;

    assert_eq!(used_up["spools"][0]["seller"], "Polymaker");
    assert_eq!(used_up["spools"][0]["order_number"], "112-4471");
}

#[tokio::test]
async fn archiving_needs_a_known_reason() {
    let service = service().await;
    let code = service.add(on_its_own_spool()).await;
    let (status, _) = service
        .post(
            &format!("/api/filament/spools/{code}/archive"),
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
    let code = service.add(on_its_own_spool()).await;
    let path = format!("/api/filament/spools/{code}");
    let edit = json!({
        "starting_weight_grams": 1000,
        "empty_spool_weight_grams": 240,
        "seller": "Bambu Lab store",
        "order_number": " 112-4471 ",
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
    assert_eq!(spool["order_number"], "112-4471");
    let edited = &spool["history"][1];
    assert_eq!(edited["kind"], "edited");
    let mut fields: Vec<_> = edited["detail"]
        .as_object()
        .expect("detail")
        .keys()
        .cloned()
        .collect();
    fields.sort();
    assert_eq!(
        fields,
        ["empty_spool_grams", "order_number", "price", "seller"]
    );
    assert_eq!(
        edited["detail"]["order_number"],
        json!({ "from": null, "to": "112-4471" })
    );

    let cleared = json!({ "starting_weight_grams": 1000, "order_number": "  " });
    let (status, spool) = service
        .send(reqwest::Method::PATCH, &path, Some(cleared))
        .await;
    assert_eq!(status, 200, "{spool}");
    assert_eq!(spool["order_number"], Value::Null);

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
async fn a_new_reusable_spool_returns_its_saved_fractional_weight() {
    let service = service().await;
    let path = "/api/filament/reusable-spools";
    let (status, added) = service
        .post(
            path,
            json!({ "name": "Refill holder", "empty_weight_grams": 173.125 }),
        )
        .await;
    assert_eq!(status, 201);
    let id: Uuid = serde_json::from_value(added["id"].clone()).expect("reusable spool ID");
    let expected = json!({ "id": id, "name": "Refill holder", "empty_grams": 173.125 });
    assert_eq!(added, expected);
    assert_eq!(
        service.get(path).await,
        json!({ "reusable_spools": [expected] })
    );
}

#[tokio::test]
async fn an_unavailable_reusable_spool_catalog_is_not_reported_as_empty() {
    let service = service().await;
    let path = "/api/filament/reusable-spools";
    let (status, saved) = service
        .post(
            path,
            json!({ "name": "Refill holder", "empty_weight_grams": 180 }),
        )
        .await;
    assert_eq!(status, 201, "{saved}");

    // Make the table unavailable without losing the saved holder.
    crate::owner_sql!(
        &service.pool,
        sqlx::query("alter table reusable_spool_types rename to unavailable_reusable_spool_types"),
        execute
    )
    .expect("take the holder catalog offline");

    let (status, failure) = service.send(reqwest::Method::GET, path, None).await;
    assert_eq!(status, 500, "{failure}");
    assert!(failure["error"].is_string(), "{failure}");
    assert!(failure.get("reusable_spools").is_none(), "{failure}");

    crate::owner_sql!(
        &service.pool,
        sqlx::query("alter table unavailable_reusable_spool_types rename to reusable_spool_types"),
        execute
    )
    .expect("restore the holder catalog");

    let (status, available) = service.send(reqwest::Method::GET, path, None).await;
    assert_eq!(status, 200, "{available}");
    assert_eq!(available, json!({ "reusable_spools": [saved] }));
}

#[tokio::test]
async fn repeating_a_holder_change_does_not_add_another_history_entry() {
    let service = service().await;
    let code = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "refill" }))
        .await;
    let (status, holder) = service
        .post(
            "/api/filament/reusable-spools",
            json!({ "name": "Workshop holder", "empty_weight_grams": 180 }),
        )
        .await;
    assert_eq!(status, 201);
    let path = format!("/api/filament/spools/{code}/holder");
    for _ in 0..2 {
        let (status, spool) = service
            .send(
                reqwest::Method::PUT,
                &path,
                Some(json!({ "reusable_spool_id": holder["id"] })),
            )
            .await;
        assert_eq!(status, 200);
        assert_eq!(spool["holder"]["name"], "Workshop holder");
        assert_eq!(kinds(&spool), ["added", "holder"]);
    }
}

#[tokio::test]
async fn a_refill_goes_on_a_reusable_spool_and_can_move_to_another() {
    let service = service().await;
    let code = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "refill" }))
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

    let holder = format!("/api/filament/spools/{code}/holder");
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
            &format!("/api/filament/spools/{code}/weight"),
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
            &format!("/api/filament/spools/{code}"),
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
    let delete = |code: &str| format!("/api/filament/spools/{code}");

    let (status, _) = service
        .send(reqwest::Method::DELETE, &delete(&mistake), None)
        .await;
    assert_eq!(status, 204);
    let (status, _) = service
        .send(reqwest::Method::GET, &delete(&mistake), None)
        .await;
    assert_eq!(status, 404);
    let left: i64 = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar("select count(*) from spool_events"),
        fetch_one
    )
    .expect("events");
    assert_eq!(left, 1, "only the other spool's history is left");

    record_drying(&service, &used).await;

    let (status, _) = service
        .send(reqwest::Method::DELETE, &delete(&used), None)
        .await;
    assert_eq!(status, 409);
    let (status, _) = service
        .send(reqwest::Method::DELETE, &delete(&mistake), None)
        .await;
    assert_eq!(status, 404);
}

async fn record_drying(service: &support::Service, code: &str) {
    let entry = Uuid::new_v4();
    let dryer = Uuid::new_v4();
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "insert into places (id, code, kind, name) values ($1, 'SUN', 'dryer', 'Sunlu')"
        )
        .bind(dryer),
        execute
    )
    .expect("dryer");
    let at = Utc.with_ymd_and_hms(2026, 12, 13, 12, 0, 0).unwrap();
    crate::owner_sql!(
        &service.pool,
        |time| sqlx::query(
            "insert into drying_entries (id, place_id, place_kind, started_at, duration_seconds, \
             temperature_celsius) values ($1, $2, 'dryer', $3, 3600, 50)",
        )
        .bind(entry)
        .bind(dryer)
        .bind(time(at)),
        execute
    )
    .expect("drying");
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "insert into drying_entry_spools (drying_entry_id, spool_id) \
             select $1, id from spools where code = $2",
        )
        .bind(entry)
        .bind(code),
        execute
    )
    .expect("dried spool");
}

/// A print names the spool it charged. Deleting that spool would drop the print, and the job's
/// usage would then be charged again to whichever spool sits in that spot.
#[tokio::test]
async fn a_spool_with_a_print_is_not_deleted_and_its_print_stays() {
    let service = service().await;
    let printed = service.add(on_its_own_spool()).await;
    let path = format!("/api/filament/spools/{printed}");
    crate::owner_sql!(
        &service.pool,
        sqlx::query(
            "insert into spool_prints (job_id, holder, position, spool_id, grams, taken) \
             select $1, 'ams:0', 1, id, 40, 40 from spools where code = $2",
        )
        .bind(Uuid::new_v4())
        .bind(&printed),
        execute
    )
    .expect("print");

    let (status, _) = service.send(reqwest::Method::DELETE, &path, None).await;
    assert_eq!(status, 409);
    let (status, _) = service.send(reqwest::Method::GET, &path, None).await;
    assert_eq!(status, 200);
    let prints: i64 = crate::owner_sql!(
        &service.pool,
        sqlx::query_scalar(
            "select count(*) from spool_prints p join spools s on s.id = p.spool_id where s.code = $1",
        )
        .bind(&printed),
        fetch_one
    )
    .expect("prints");
    assert_eq!(prints, 1, "the print still names its spool");
}

#[tokio::test]
async fn a_spool_whose_empty_weight_is_not_known_is_weighed_once_it_is_given() {
    let service = service().await;
    let code = service
        .add(json!({ "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool" }))
        .await;
    let weigh = format!("/api/filament/spools/{code}/weight");

    let (status, _) = service.post(&weigh, json!({ "scale_grams": 900 })).await;
    assert_eq!(status, 422, "a scale reading needs the empty weight");
    let (status, spool) = service
        .send(
            reqwest::Method::PATCH,
            &format!("/api/filament/spools/{code}"),
            Some(json!({ "starting_weight_grams": 1000, "empty_spool_weight_grams": 200 })),
        )
        .await;
    assert_eq!(status, 200, "{spool}");
    let (_, spool) = service.post(&weigh, json!({ "scale_grams": 900 })).await;
    assert_eq!(spool["remaining_grams"], 700.0);
}
