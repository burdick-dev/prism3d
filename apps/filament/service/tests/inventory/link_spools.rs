//! Linking custom spools to the catalog (#123): a custom spool that
//! matches a catalog color is suggested, with each value that differs; linking keeps the values
//! the person chose and the ones only the spool has, and goes into its history.

use crate::support;

use chrono::{TimeZone, Utc};
use filament_service::Database;
use serde_json::Value;
use serde_json::json;
use sqlx::PgConnection;
use support::BASIC_RED;
use support::Service;
use support::kinds;
use support::service;
use uuid::Uuid;

/// A blank custom spool of Bambu Lab PLA Basic in Red, typed with its own hex, a bed of `bed` °C
/// and a max flow the catalog lacks.
fn red(bed: f64) -> Value {
    json!({
        "custom": {
            "from": null,
            "values": {
                "brand": "Bambu Lab", "filament.name": "PLA Basic", "filament.material": "PLA",
                "color.name": "Red", "color.hex": "#C42F22",
                "filament.bed": { "min": bed, "max": bed }, "filament.max_flow": 21.0,
            },
        },
        "starting_weight_grams": 1000,
        "bought_as": "spool",
        "size": { "weight": 1000, "diameter": 1.75, "refill": false },
    })
}

fn moss() -> Value {
    let mut form = red(60.0);
    form["custom"]["values"] = json!({
        "brand": "Acme", "filament.name": "Matte", "filament.material": "PLA", "color.name": "Moss",
    });
    form
}

fn bed(degrees: f64) -> Value {
    json!({ "min": degrees, "max": degrees })
}

/// The rows a suggestion lists, as (key, spool's value, spools).
fn rows(suggestion: &Value) -> Vec<(String, Value, Value)> {
    suggestion["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| {
            let key = row["key"].as_str().expect("key").to_string();
            (key, row["spool"].clone(), row["spools"].clone())
        })
        .collect()
}

/// Each row of `suggestion` chosen as `keep` answers for it.
fn choices(suggestion: &Value, keep: impl Fn(&Value) -> &'static str) -> Value {
    let rows = suggestion["rows"].as_array().expect("rows").iter();
    rows.map(|row| {
        json!({ "key": row["key"], "spool": row["spool"], "catalog": row["catalog"], "keep": keep(row) })
    })
    .collect()
}

async fn edits_of(service: &Service, code: &str) -> (Option<String>, Value) {
    let (catalog, edits): (Option<Uuid>, Value) = crate::owner_sql!(
        &service.pool,
        sqlx::query_as("select catalog_id, details_edited from spools where code = $1").bind(code),
        fetch_one
    )
    .expect("spool");
    (catalog.map(|id| id.to_string()), edits)
}

#[tokio::test]
async fn custom_spools_matching_a_catalog_color_are_suggested_with_each_value_that_differs() {
    let service = service().await;
    let first = service.add(red(60.0)).await;
    let second = service.add(red(55.0)).await;
    let other = service.add(moss()).await;
    let linked = service
        .add(json!({
            "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool",
        }))
        .await;

    let suggestions = service.get("/api/filament/spools/links").await;
    let [suggestion] = suggestions.as_array().expect("list").as_slice() else {
        panic!("one suggestion: {suggestions}");
    };
    assert_eq!(suggestion["color"]["id"], BASIC_RED);
    assert_eq!(suggestion["color"]["name"], "Red");
    assert_eq!(suggestion["filament"]["brand"], "Bambu Lab");
    assert_eq!(suggestion["filament"]["name"], "PLA Basic");
    assert_eq!(suggestion["spools"], json!([first, second]));
    assert_eq!(
        rows(suggestion),
        [
            ("filament.bed".to_string(), bed(60.0), json!([first])),
            ("filament.bed".to_string(), bed(55.0), json!([second])),
            (
                "color.hex".to_string(),
                json!("#C42F22"),
                json!([first, second])
            ),
        ],
        "the max flow only the spools have is not listed"
    );
    assert_eq!(
        suggestion["rows"][0]["catalog"],
        json!({ "min": 35.0, "max": 45.0 })
    );

    let one = service
        .get(&format!("/api/filament/spools/{second}/link"))
        .await;
    assert_eq!(one["spools"], json!([second]));
    assert_eq!(rows(&one).len(), 2);
    let path = |code: &str| format!("/api/filament/spools/{code}/link");
    let none = service.get(&path(&linked)).await;
    assert_eq!(none, Value::Null, "a linked spool has no suggestion");
    assert_eq!(service.get(&path(&other)).await, Value::Null);
    let (status, _) = service
        .send(reqwest::Method::GET, "/api/filament/spools/99/link", None)
        .await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn linking_keeps_the_chosen_values_and_those_only_the_spool_has() {
    let service = service().await;
    let first = service.add(red(60.0)).await;
    let second = service.add(red(55.0)).await;
    let suggestions = service.get("/api/filament/spools/links").await;
    let suggestion = &suggestions[0];
    let keep = |row: &Value| {
        if row["key"] == "filament.bed" && row["spool"] == bed(60.0) {
            "spool"
        } else {
            "catalog"
        }
    };
    let form = json!({
        "color_id": BASIC_RED, "spools": [second, first, second], "choices": choices(suggestion, keep),
    });
    let (status, body) = service.post("/api/filament/spools/link", form).await;
    assert_eq!(status, 200, "{body}");
    let spools = body["spools"].as_array().expect("linked spools");
    assert_eq!(spools.len(), 2, "a repeated code links only once");
    for (spool, code) in spools.iter().zip([&first, &second]) {
        assert_eq!(
            spool["code"], *code,
            "answered in the order the spools were added"
        );
        assert_eq!(spool["custom"], false);
        assert_eq!(kinds(spool), ["added", "linked"]);
    }
    assert_eq!(
        spools[1]["history"][1]["detail"]["kept"],
        json!(["filament.max_flow"]),
        "each spool records its own choices"
    );

    let (link, edits) = edits_of(&service, &first).await;
    assert_eq!(link.as_deref(), Some(BASIC_RED));
    assert_eq!(
        edits,
        json!({ "filament.bed": bed(60.0), "filament.max_flow": 21.0 })
    );
    let (link, edits) = edits_of(&service, &second).await;
    assert_eq!(link.as_deref(), Some(BASIC_RED));
    assert_eq!(edits, json!({ "filament.max_flow": 21.0 }));

    let values = service
        .get(&format!("/api/filament/spools/{second}/details"))
        .await;
    assert_eq!(values["custom"], false);
    assert_eq!(values["values"]["color"]["hex"], "#C12E1F");
    assert_eq!(
        values["values"]["filament"]["bed"],
        json!({ "min": 35.0, "max": 45.0 })
    );
    assert_eq!(values["values"]["size"]["empty_spool_weight"], 250.0);
    let spool = service.get(&format!("/api/filament/spools/{first}")).await;
    assert_eq!(kinds(&spool), ["added", "linked"]);
    let linked = &spool["history"][1]["detail"];
    assert_eq!(linked["catalog_id"], BASIC_RED);
    assert_eq!(linked["kept"], json!(["filament.bed", "filament.max_flow"]));
    assert_eq!(service.get("/api/filament/spools/links").await, json!([]));
}

#[tokio::test]
async fn all_linked_spools_are_answered_from_the_same_snapshot() -> sqlx::Result<()> {
    let service = service().await;
    let Database::Postgres(pool) = &service.pool else {
        eprintln!("Snapshot interleaving fixture needs PostgreSQL's table lock and wait events");
        return Ok(());
    };
    let first = service.add(red(60.0)).await;
    let second = service.add(red(55.0)).await;
    let suggestions = service.get("/api/filament/spools/links").await;
    let form = json!({
        "color_id": BASIC_RED, "spools": [second, first],
        "choices": choices(&suggestions[0], |_| "catalog"),
    });

    // Pause the response while it reads recent prints, after the link commits and the response
    // has taken its snapshot. A concurrent edit can still commit while the reader waits.
    let mut lock = pool.begin().await?;
    sqlx::query("lock table spool_prints in access exclusive mode")
        .execute(&mut *lock)
        .await?;
    let response = service.post("/api/filament/spools/link", form);
    tokio::pin!(response);
    tokio::select! {
        reply = &mut response => panic!("link finished while prints were locked: {reply:?}"),
        waiting = wait_for_print_read(&mut lock) => waiting?,
    }
    let update =
        sqlx::query("update spools set notes = 'Written after the read began' where code = $1")
            .bind(&second)
            .execute(&mut *lock)
            .await?;
    assert_eq!(update.rows_affected(), 1);
    sqlx::query(
        "with job as (insert into filament_job_display (id, name, started_at, state) \
         values ($2, 'Late print', $3, 'printing') returning id) \
         insert into spool_prints (job_id, holder, position, spool_id, grams) \
         select job.id, 'ams:0', 1, s.id, 10 from job cross join spools s where s.code = $1",
    )
    .bind(&second)
    .bind(Uuid::new_v4())
    .bind(Utc.with_ymd_and_hms(2026, 12, 13, 12, 0, 0).unwrap())
    .execute(&mut *lock)
    .await?;
    lock.commit().await?;

    let (status, body) = response.await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["spools"][0]["code"], first.as_str());
    assert_eq!(body["spools"][1]["code"], second.as_str());
    assert_eq!(body["spools"][1]["notes"], Value::Null);
    assert_eq!(body["spools"][1]["prints"], json!([]));
    let later = service.get(&format!("/api/filament/spools/{second}")).await;
    assert_eq!(later["notes"], "Written after the read began");
    assert_eq!(values(&later, "prints", "name"), ["Late print"]);
    Ok(())
}

/// Waits on the connection holding the table lock, without repeated client round trips.
async fn wait_for_print_read(lock: &mut PgConnection) -> sqlx::Result<()> {
    sqlx::query(
        "do $wait$
         declare deadline timestamptz := clock_timestamp() + interval '5 seconds';
         begin
             loop
                 perform pg_stat_clear_snapshot();
                 if exists (select 1 from pg_stat_activity where wait_event_type = 'Lock'
                            and pg_backend_pid() = any(pg_blocking_pids(pid))
                            and query like '%spool_prints%' and query like '%filament_job_display%') then
                     return;
                 end if;
                 if clock_timestamp() >= deadline then
                     raise exception 'link response did not wait to read recent prints';
                 end if;
                 perform pg_sleep(0.01);
             end loop;
         end; $wait$",
    )
    .execute(lock)
    .await?;
    Ok(())
}

#[tokio::test]
async fn linked_spools_keep_their_own_tags_runs_history_and_recent_prints() -> sqlx::Result<()> {
    let service = service().await;
    let first = service.add(red(60.0)).await;
    let second = service.add(red(55.0)).await;
    let other = service.add(moss()).await;
    service.tag(&first, "FIRST").await;
    service.tag(&second, "SECOND").await;
    seed_prints(&service, &first, &second).await?;
    record_drying(&service, &[&second, &other, &first], "Shared", "2024-12-07").await;
    record_drying(&service, &[&first], "Just the first", "2024-12-08").await;

    let suggestions = service.get("/api/filament/spools/links").await;
    let form = json!({
        "color_id": BASIC_RED, "spools": [second, first],
        "choices": choices(&suggestions[0], |_| "catalog"),
    });
    let (status, body) = service.post("/api/filament/spools/link", form).await;
    assert_eq!(status, 200, "{body}");
    let first_spool = &body["spools"][0];
    let second_spool = &body["spools"][1];
    assert_eq!(first_spool["code"], first.as_str());
    assert_eq!(second_spool["code"], second.as_str());
    assert_eq!(values(first_spool, "tags", "value"), ["FIRST"]);
    assert_eq!(values(second_spool, "tags", "value"), ["SECOND"]);
    assert_eq!(kinds(first_spool), ["added", "linked"]);
    assert_eq!(kinds(second_spool), ["added", "linked"]);
    assert_eq!(
        values(first_spool, "drying", "notes"),
        ["Just the first", "Shared"]
    );
    assert_eq!(values(second_spool, "drying", "notes"), ["Shared"]);
    assert_eq!(first_spool["drying"][1], second_spool["drying"][0]);
    assert_eq!(
        values(&second_spool["drying"][0], "spools", "code"),
        [&first, &second, &other].map(|code| json!(code))
    );
    assert_eq!(
        values(first_spool, "prints", "name"),
        ["Part 5", "Part 4", "Part 3", "Part 2"]
    );
    assert_eq!(first_spool["prints"][0]["grams"], 15.0);
    assert_eq!(values(second_spool, "prints", "name"), ["Part 1"]);
    assert_eq!(second_spool["prints"][0]["grams"], 20.0);
    Ok(())
}

fn values(spool: &Value, list: &str, field: &str) -> Vec<Value> {
    spool[list]
        .as_array()
        .expect("list")
        .iter()
        .map(|row| row[field].clone())
        .collect()
}

async fn record_drying(service: &Service, codes: &[&str], notes: &str, day: &str) {
    let (status, body) = service
        .post(
            "/api/filament/drying",
            json!({ "spools": codes, "notes": notes, "temperature_celsius": 55, "hours": 4,
                "started_at": format!("{day}T14:00:00Z") }),
        )
        .await;
    assert_eq!(status, 201, "{body}");
}

async fn seed_prints(service: &Service, first: &str, second: &str) -> sqlx::Result<()> {
    for part in 1..=5 {
        let job = Uuid::new_v4();
        let started = Utc.with_ymd_and_hms(2026, 12, part, 12, 0, 0).unwrap();
        crate::owner_sql!(
            &service.pool,
            |time| sqlx::query(
                "insert into filament_job_display (id, name, printer, started_at, state) \
                 values ($1, $2, 'Workshop', $3, 'printing')",
            )
            .bind(job)
            .bind(format!("Part {part}"))
            .bind(time(started)),
            execute
        )?;
        let slots = [(1, first, 12), (2, first, 3), (3, second, 20)];
        let count = if part == 1 { 3 } else { 2 };
        for &(position, code, grams) in &slots[..count] {
            crate::owner_sql!(
                &service.pool,
                sqlx::query(
                    "insert into spool_prints (job_id, holder, position, spool_id, grams) \
                     select $1, 'ams:0', $2, id, $3 from spools where code = $4",
                )
                .bind(job)
                .bind(position)
                .bind(grams)
                .bind(code),
                execute
            )?;
        }
    }
    Ok(())
}

#[tokio::test]
async fn a_link_is_refused_for_a_value_not_chosen_a_linked_spool_and_an_unknown_one() {
    let service = service().await;
    let custom = service.add(red(60.0)).await;
    let linked = service
        .add(json!({
            "color_id": BASIC_RED, "starting_weight_grams": 1000, "bought_as": "spool",
        }))
        .await;
    let link = |spools: Value, choices: Value| json!({ "color_id": BASIC_RED, "spools": spools, "choices": choices });

    let suggestion = service
        .get(&format!("/api/filament/spools/{custom}/link"))
        .await;
    let mut partly = choices(&suggestion, |_| "spool");
    partly.as_array_mut().expect("choices").pop();
    let (status, body) = service
        .post("/api/filament/spools/link", link(json!([custom]), partly))
        .await;
    assert_eq!(status, 409);
    assert_eq!(
        body["error"],
        "These spools changed since you looked. Review the values again."
    );
    assert_eq!(
        edits_of(&service, &custom).await.0,
        None,
        "nothing was linked"
    );

    let all = choices(&suggestion, |_| "spool");
    let (status, body) = service
        .post(
            "/api/filament/spools/link",
            link(json!([custom, linked]), all.clone()),
        )
        .await;
    assert_eq!(status, 409);
    assert_eq!(
        body["error"],
        format!("Spool {linked} (Bambu Lab PLA Basic Red) is already linked to the catalog.")
    );
    assert_eq!(
        edits_of(&service, &custom).await.0,
        None,
        "nothing was linked"
    );
    let unchanged = service.get(&format!("/api/filament/spools/{custom}")).await;
    assert_eq!(kinds(&unchanged), ["added"], "no link was recorded");

    let (status, _) = service
        .post(
            "/api/filament/spools/link",
            link(json!([custom, "00000"]), all.clone()),
        )
        .await;
    assert_eq!(status, 404);
    let elsewhere = json!({
        "color_id": "00000000-0000-4000-8000-000000000000", "spools": [custom], "choices": all,
    });
    let (status, body) = service.post("/api/filament/spools/link", elsewhere).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"], "That color is not in the catalog.");
    let (status, _) = service
        .post("/api/filament/spools/link", link(json!([]), json!([])))
        .await;
    assert_eq!(status, 422);

    let (status, _) = service
        .post("/api/filament/spools/link", link(json!([custom]), all))
        .await;
    assert_eq!(status, 200);
    let (_, edits) = edits_of(&service, &custom).await;
    assert_eq!(
        edits,
        json!({ "filament.bed": bed(60.0), "color.hex": "#C42F22", "filament.max_flow": 21.0 }),
        "every value kept from the spool is its own"
    );
}

#[tokio::test]
async fn a_custom_spool_can_be_linked_to_a_color_the_person_found() {
    let service = service().await;
    let custom = service.add(moss()).await;
    let path = format!("/api/filament/spools/{custom}/link");
    assert_eq!(
        service.get(&path).await,
        Value::Null,
        "Moss matches nothing"
    );

    let chosen = service.get(&format!("{path}?color={BASIC_RED}")).await;
    assert_eq!(chosen["color"]["id"], BASIC_RED);
    assert_eq!(chosen["spools"], json!([custom]));
    let keys: Vec<String> = rows(&chosen).into_iter().map(|(key, _, _)| key).collect();
    assert_eq!(
        keys,
        ["brand", "filament.name", "color.name"],
        "each value both have that differs"
    );

    let keep = |row: &Value| {
        if row["key"] == "color.name" {
            "spool"
        } else {
            "catalog"
        }
    };
    let form = json!({
        "color_id": BASIC_RED, "spools": [custom], "choices": choices(&chosen, keep),
    });
    let (status, body) = service.post("/api/filament/spools/link", form).await;
    assert_eq!(status, 200, "{body}");
    let (link, edits) = edits_of(&service, &custom).await;
    assert_eq!(link.as_deref(), Some(BASIC_RED));
    assert_eq!(edits["color.name"], "Moss");
    assert_eq!(edits.get("brand"), None);

    let (status, _) = service
        .send(
            reqwest::Method::GET,
            &format!("{path}?color={BASIC_RED}"),
            None,
        )
        .await;
    assert_eq!(status, 409, "a linked spool has nothing to choose");
    let other = service.add(moss()).await;
    let unknown =
        format!("/api/filament/spools/{other}/link?color=00000000-0000-4000-8000-000000000000");
    let (status, body) = service.send(reqwest::Method::GET, &unknown, None).await;
    assert_eq!(status, 422);
    assert_eq!(body["error"], "That color is not in the catalog.");
}
