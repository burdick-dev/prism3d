//! Drying entries from what an AMS reports (#12): each spool in a dried position gets an entry in
//! the AMS's place, shown while the run goes on and given its length when it ends. The printer
//! service writes `ams_drying_runs` and `ams_drying_spots`; these tests write its rows directly.

// AMS drying needs only part of the shared service helper.
#[allow(dead_code)]
mod support;

use reqwest::Method;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;
use support::BASIC_RED;
use support::Service;
use uuid::Uuid;

const H3C: Uuid = Uuid::from_u128(3);
const SERIAL: &str = "3H0000000000001";
/// Times below are hours before noon on 12 Dec, so each length is exact.
const TAG: &str = "A1B2C3D4E5F60718293A4B5C6D7E8F90";

/// The H3C with its AMS 3H of nine loaded positions, as the printer service writes them.
async fn workshop(pool: &PgPool) {
    sqlx::query("insert into printers (id, name, model) values ($1, 'h3c', 'H2C')")
        .bind(H3C)
        .execute(pool)
        .await
        .expect("printer");
    positions(pool).await;
}

/// The AMS 3H's nine loaded positions, seen a day ago.
async fn positions(pool: &PgPool) {
    sqlx::query(
        "insert into printer_positions (printer_id, holder, unit_id, unit_serial, unit_model, \
         position, loaded, material, seen_at) \
         select $1, 'ams:32', 32, $2, 'AMS 3H', n, true, 'PLA', now() - interval '1 day' \
         from generate_series(1, 9) n",
    )
    .bind(H3C)
    .bind(SERIAL)
    .execute(pool)
    .await
    .expect("positions");
}

async fn service() -> (Service, Value) {
    let service = support::service().await;
    workshop(&service.pool).await;
    let places = service.get("/api/filament/places").await;
    let ams = places["places"]
        .as_array()
        .expect("places")
        .iter()
        .find(|place| place["kind"] == "ams")
        .expect("the AMS")["id"]
        .clone();
    (service, ams)
}

/// A spool of Basic Red in AMS position `position`, with the RFID tag `tag`.
async fn spool(service: &Service, ams: &Value, position: i32, tag: Option<&str>) -> String {
    let code = service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
            "place_id": ams,
            "position": position,
        }))
        .await;
    if let Some(tag) = tag {
        service.tag(&code, tag).await;
    }
    code
}

/// A run the AMS started `hours_ago` at 55 °C, as the printer service records it.
async fn run(pool: &PgPool, hours_ago: f64) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into ams_drying_runs (id, printer_id, holder, unit_id, unit_serial, unit_name, \
         started_at, temperature_celsius) values ($1, $2, 'ams:32', 32, $3, 'AMS 3H', \
         timestamptz '2026-12-12 12:00:00+00' - make_interval(secs => $4 * 3600), 55)",
    )
    .bind(id)
    .bind(H3C)
    .bind(SERIAL)
    .bind(hours_ago)
    .execute(pool)
    .await
    .expect("run");
    id
}

/// What was in `position` from `hours_ago`, with the RFID tag `tag`.
async fn spot(pool: &PgPool, run: Uuid, position: i32, hours_ago: f64, tag: Option<&str>) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into ams_drying_spots (id, run_id, position, present_from, tag_kind, tag, material) \
         values ($1, $2, $3, timestamptz '2026-12-12 12:00:00+00' - make_interval(secs => $4 * 3600), \
         case when $5::text is null then null else 'bambu_rfid' end, $5, 'PLA')",
    )
    .bind(id)
    .bind(run)
    .bind(position)
    .bind(hours_ago)
    .bind(tag)
    .execute(pool)
    .await
    .expect("spot");
    id
}

/// The spot's spool was gone, or the run ended, `hours_ago`.
async fn gone(pool: &PgPool, spot: Uuid, hours_ago: f64) {
    sqlx::query(
        "update ams_drying_spots set present_until = timestamptz '2026-12-12 12:00:00+00' - make_interval(secs => $2 * 3600) \
         where id = $1",
    )
    .bind(spot)
    .bind(hours_ago)
    .execute(pool)
    .await
    .expect("gone");
}

async fn drying(service: &Service, code: &str) -> Vec<Value> {
    let spool = service.get(&format!("/api/filament/spools/{code}")).await;
    spool["drying"].as_array().expect("drying").clone()
}

#[tokio::test]
async fn each_dried_spool_shows_its_run_from_the_ams_while_it_runs_and_its_own_time_once_it_ends() {
    let (service, ams) = service().await;
    let pool = &service.pool;
    let tagged = spool(&service, &ams, 6, Some(TAG)).await;
    let untagged = spool(&service, &ams, 8, None).await;
    let elsewhere = spool(&service, &ams, 1, None).await;
    let dried = run(pool, 3.0).await;
    let six = spot(pool, dried, 6, 3.0, Some(TAG)).await;
    let eight = spot(pool, dried, 8, 2.0, None).await;

    let running = &drying(&service, &tagged).await[0];
    assert_eq!(
        (
            &running["from_ams"],
            &running["unit"],
            &running["place"]["name"],
            &running["temperature_celsius"],
            &running["hours"],
        ),
        (
            &json!(true),
            &json!("AMS 3H"),
            &json!("h3c A"),
            &json!(55),
            &Value::Null
        ),
        "shown from the start, with no length yet"
    );
    assert!(drying(&service, &elsewhere).await.is_empty(), "not dried");

    // The run ends an hour ago; the untagged spool was put in an hour after it started.
    gone(pool, six, 1.0).await;
    gone(pool, eight, 1.0).await;
    let ended = &drying(&service, &tagged).await[0];
    assert_eq!(
        (&ended["hours"], &ended["from_ams"]),
        (&json!(2.0), &json!(true))
    );
    let later = drying(&service, &untagged).await;
    assert_eq!(later.len(), 1);
    assert_eq!(later[0]["hours"], json!(1.0), "only the time it was there");
    assert_eq!(drying(&service, &tagged).await.len(), 1, "applied once");

    let id = ended["id"].as_str().expect("id");
    let (status, body) = service
        .send(
            Method::PATCH,
            &format!("/api/filament/drying/{id}"),
            Some(json!({ "temperature_celsius": 50, "hours": 7, "started_at": "2026-12-08T13:00:00Z" })),
        )
        .await;
    assert_eq!(
        status, 422,
        "a person cannot edit what the AMS recorded: {body}"
    );
}

#[tokio::test]
async fn a_spot_with_no_spool_of_yours_when_first_seen_credits_none_put_there_later() {
    let (service, ams) = service().await;
    let pool = &service.pool;
    let first = spool(&service, &ams, 1, None).await;
    let dried = run(pool, 2.0).await;
    let empty = spot(pool, dried, 6, 2.0, None).await;
    drying(&service, &first).await;
    let later = spool(&service, &ams, 6, None).await;
    gone(pool, empty, 0.0).await;
    assert!(drying(&service, &later).await.is_empty());
}

#[tokio::test]
async fn one_scan_ends_an_existing_entry_and_records_a_new_spool() -> sqlx::Result<()> {
    let (service, ams) = service().await;
    let pool = &service.pool;
    let first = spool(&service, &ams, 6, Some(TAG)).await;
    let second = spool(&service, &ams, 8, None).await;
    let dried = run(pool, 3.0).await;
    let there = spot(pool, dried, 6, 3.0, Some(TAG)).await;
    let old = drying(&service, &first).await;
    assert_eq!(old[0]["hours"], Value::Null);

    let mut pause = pool.begin().await?;
    sqlx::query("select pg_advisory_xact_lock(hashtext('filament: ams drying'))")
        .execute(&mut *pause)
        .await?;
    gone(pool, there, 1.0).await;
    spot(pool, dried, 8, 1.0, None).await;
    pause.commit().await?;

    let ended = drying(&service, &first).await;
    let started = drying(&service, &second).await;
    assert_eq!(ended.len(), 1);
    assert_eq!(ended[0]["id"], old[0]["id"]);
    assert_eq!(ended[0]["hours"], json!(2.0));
    assert_eq!(started.len(), 1);
    assert_eq!(started[0]["hours"], Value::Null);
    assert_eq!(started[0]["spools"][0]["code"], second.as_str());
    Ok(())
}

#[tokio::test]
async fn an_entry_recorded_before_its_ams_was_a_place_gets_the_place_and_keeps_its_spool_and_values()
 {
    let service = support::service().await;
    let pool = &service.pool;
    // The printer service wrote the run, but not yet the AMS's positions.
    sqlx::query("insert into printers (id, name, model) values ($1, 'h3c', 'H2C')")
        .bind(H3C)
        .execute(pool)
        .await
        .expect("printer");
    let tagged = service
        .add(json!({
            "color_id": BASIC_RED,
            "starting_weight_grams": 1000,
            "bought_as": "refill",
        }))
        .await;
    service.tag(&tagged, TAG).await;
    let dried = run(pool, 3.0).await;
    let there = spot(pool, dried, 6, 3.0, Some(TAG)).await;
    let first = drying(&service, &tagged).await;
    assert_eq!(
        (first.len(), &first[0]["place"]),
        (1, &Value::Null),
        "recorded on the tagged spool, with no place yet"
    );

    // The spool leaves after 2 h at 55 °C, and the run goes on at 65 °C.
    gone(pool, there, 1.0).await;
    sqlx::query("update ams_drying_spots set temperature_celsius = 55 where id = $1")
        .bind(there)
        .execute(pool)
        .await
        .expect("ended at 55");
    assert_eq!(drying(&service, &tagged).await[0]["hours"], json!(2.0));
    sqlx::query("update ams_drying_runs set temperature_celsius = 65 where id = $1")
        .bind(dried)
        .execute(pool)
        .await
        .expect("hotter");

    // The positions arrive: the AMS becomes a place.
    positions(pool).await;
    let later = drying(&service, &tagged).await;
    assert_eq!(later.len(), 1, "still one entry");
    assert_eq!(later[0]["place"]["name"], "h3c A");
    assert_eq!(
        (&later[0]["temperature_celsius"], &later[0]["hours"]),
        (&json!(55), &json!(2.0)),
        "an ended entry keeps what it was when it ended"
    );
    assert_eq!(later[0]["id"], first[0]["id"]);
    assert_eq!(
        later[0]["spools"][0]["code"],
        json!(tagged),
        "the same spool"
    );
}

#[tokio::test]
async fn a_spool_that_left_before_the_run_got_hotter_keeps_its_temperature() {
    let (service, ams) = service().await;
    let pool = &service.pool;
    let tagged = spool(&service, &ams, 6, Some(TAG)).await;
    let dried = run(pool, 3.0).await;
    let there = spot(pool, dried, 6, 3.0, Some(TAG)).await;
    // The printer service ended the spool's time at 55 °C; the run then went on at 65 °C, all
    // before this service read either.
    gone(pool, there, 1.0).await;
    sqlx::query("update ams_drying_spots set temperature_celsius = 55 where id = $1")
        .bind(there)
        .execute(pool)
        .await
        .expect("ended at 55");
    sqlx::query("update ams_drying_runs set temperature_celsius = 65 where id = $1")
        .bind(dried)
        .execute(pool)
        .await
        .expect("hotter");
    let entries = drying(&service, &tagged).await;
    assert_eq!(
        (&entries[0]["temperature_celsius"], &entries[0]["hours"]),
        (&json!(55), &json!(2.0))
    );
}

#[tokio::test]
async fn a_spool_that_left_before_the_run_had_a_temperature_never_takes_a_later_one() {
    let (service, ams) = service().await;
    let pool = &service.pool;
    let tagged = spool(&service, &ams, 6, Some(TAG)).await;
    let dried = run(pool, 3.0).await;
    // The run's temperature was not known when the spool's time ended; it is set to 55 °C after.
    let there = spot(pool, dried, 6, 3.0, Some(TAG)).await;
    gone(pool, there, 1.0).await;
    let entries = drying(&service, &tagged).await;
    assert_eq!(
        (&entries[0]["temperature_celsius"], &entries[0]["hours"]),
        (&Value::Null, &json!(2.0))
    );
}
