//! The stock record must never hide what the printer actually reports.

use crate::support::{BASIC_RED, service};
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn places_shows_all_nine_ams_positions_independently_of_inventory() -> sqlx::Result<()> {
    let service = service().await;
    let printer = Uuid::new_v4();
    sqlx::query(
        "insert into printers (id, name, model, status, offline_since) \
                 values ($1, 'Workshop', 'bambu-h3c', 'ready', now() - interval '1 day')",
    )
    .bind(printer)
    .execute(&service.pool)
    .await?;
    let spool = service
        .add(json!({
            "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool"
        }))
        .await;
    service.tag(&spool, "CAFE").await;
    sqlx::query(
        "insert into printer_positions (printer_id, holder, unit_id, unit_model, position, \
         loaded, material, color, remaining, tag_kind, tag, note) \
         select $1, 'ams:32', 32, 'AMS 3H', n, n not in (6, 7), \
           case when n <= 5 or n = 9 then 'PLA' end, \
           (array['#2355AC','#FFFFFF','#796557','#000000','#676F4C',null,null,null,'#6C5139'])[n], \
           (array[91,91,94,99,61,null,null,null,100])[n], \
           case when n in (3, 9) then 'bambu_rfid' end, \
           case when n = 3 then 'cafe' when n = 9 then 'BEEF' end, \
           case when n = 1 then 'may_be_on_external_holder' end \
         from generate_series(1, 9) n",
    )
    .bind(printer)
    .execute(&service.pool)
    .await?;

    let answer = service.get("/api/filament/places").await;
    let unit = &answer["places"][0];
    assert_eq!(unit["printer"]["offline"], false);
    assert_eq!(unit["spools"][0]["code"], spool);
    assert_eq!(unit["spools"][0]["position"], 3);
    assert_eq!(unit["spools"][0]["remaining_grams"], 1000.0);
    let readings = unit["readings"].as_array().unwrap();
    assert_eq!(readings.len(), 9);
    assert_eq!(readings.iter().filter(|r| r["loaded"] == true).count(), 7);
    assert_eq!(readings[2]["color"], "#796557");
    assert_eq!(readings[2]["linked_code"], spool);
    assert_eq!(readings[2]["remaining"], 94.0);
    assert_eq!(readings[5]["loaded"], false);
    assert_eq!(readings[7]["loaded"], true);
    assert!(readings[7]["material"].is_null());
    assert!(readings[7]["remaining"].is_null());
    assert_eq!(readings[8]["position"], 9);
    assert_eq!(readings[8]["color"], "#6C5139");
    assert_eq!(unit["notes"][0]["position"], 1);
    let reports = unit["reported"].as_array().unwrap();
    assert!(
        reports
            .iter()
            .any(|r| r["position"] == 3 && r["rfid_tag"].is_null())
    );
    assert!(reports.iter().any(|r| r["rfid_tag"]["value"] == "BEEF"));
    Ok(())
}

#[tokio::test]
async fn an_external_holder_also_reports_its_own_filament() {
    let service = service().await;
    service.reads(Uuid::new_v4(), "external:255", 1, None).await;
    let answer = service.get("/api/filament/places").await;
    let holder = &answer["places"][0];
    assert_eq!(holder["kind"], "external");
    assert_eq!(holder["readings"][0]["position"], serde_json::Value::Null);
    assert_eq!(holder["readings"][0]["loaded"], true);
    assert_eq!(holder["readings"][0]["material"], "PLA");
}

#[tokio::test]
async fn assignment_rechecks_the_report_but_not_consumption() -> sqlx::Result<()> {
    let service = service().await;
    let printer = Uuid::new_v4();
    service.reads(printer, "ams:0", 1, None).await;
    let spool = service
        .add(json!({
            "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool"
        }))
        .await;
    let path = format!("/api/filament/spools/{spool}/place");
    let places = service.get("/api/filament/places").await;
    let ams = &places["places"][0];
    let mut request = json!({
        "place": ams["code"], "position": 1,
        "expected": { "place": ams["code"], "occupants": [], "seen_at": ams["readings"][0]["seen_at"] }
    });
    service.reads(printer, "ams:0", 1, Some("BEEF")).await;
    let (status, answer) = service
        .send(reqwest::Method::PUT, &path, Some(request.clone()))
        .await;
    assert_eq!(status, 409, "{answer}");
    let places = service.get("/api/filament/places").await;
    request["expected"]["seen_at"] = places["places"][0]["readings"][0]["seen_at"].clone();
    sqlx::query("update printer_positions set remaining = 85")
        .execute(&service.pool)
        .await?;
    let (status, answer) = service
        .send(reqwest::Method::PUT, &path, Some(request))
        .await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["place"]["position"], 1);
    Ok(())
}

#[tokio::test]
async fn a_holder_without_a_sensor_does_not_report_empty_or_eject_its_spool() -> sqlx::Result<()> {
    let service = service().await;
    let printer = Uuid::new_v4();
    service.reads(printer, "external", 1, None).await;
    let places = service.get("/api/filament/places").await;
    let spool = service
        .add(json!({
            "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool",
            "place": places["places"][0]["code"]
        }))
        .await;
    sqlx::query("update printer_positions set loaded = false, unreported = true, seen_at = now()")
        .execute(&service.pool)
        .await?;
    let places = service.get("/api/filament/places").await;
    assert_eq!(places["places"][0]["readings"], json!([]));
    assert_eq!(places["places"][0]["spools"][0]["code"], spool);
    Ok(())
}
