//! Saving drying runs with no spools, a failed write, or a change to what the printer reports.

use serde_json::json;

use super::*;

#[tokio::test]
async fn an_empty_drying_run_is_recorded_but_publishes_no_visit() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut drying = Drying::default();
    drying
        .after_poll(pool, printer, &poll(&pro("1023", [("", None); 4])))
        .await;
    assert_eq!(runs(pool).await.len(), 1);
    assert!(spots(pool).await.is_empty());
    assert!(published(pool).await.is_empty());
}

#[tokio::test]
async fn a_refused_spot_leaves_no_partial_run_and_the_next_poll_retries_it() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    sqlx::query("alter table ams_drying_spots add constraint refuse_eight check (position <> 8)")
        .execute(pool)
        .await
        .expect("refuse");

    let mut drying = Drying::default();
    let report = poll(&h3c("21", 55));
    assert!(drying.record(pool, printer, &report).await.is_err());
    assert!(runs(pool).await.is_empty());
    assert!(spots(pool).await.is_empty());
    assert!(published(pool).await.is_empty());

    sqlx::query("alter table ams_drying_spots drop constraint refuse_eight")
        .execute(pool)
        .await
        .expect("allow");
    drying.record(pool, printer, &report).await.expect("retry");
    let recorded: Vec<Uuid> = sqlx::query_scalar("select id from ams_drying_runs")
        .fetch_all(pool)
        .await
        .expect("runs");
    assert_eq!(recorded.len(), 1);
    let visits = published(pool).await;
    assert_eq!(visits.len(), 2);
    assert!(
        visits
            .iter()
            .all(|visit| visit.run == recorded[0].into() && visit.revision.get() == 1)
    );
    assert_eq!(open_spots(pool).await, 2, "both spots were written");
}

#[tokio::test]
async fn a_report_that_does_not_say_whether_it_dries_never_credits_a_new_spool() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut drying = Drying::default();
    drying
        .after_poll(pool, printer, &poll(&h3c("21", 55)))
        .await;
    assert_eq!(open_spots(pool).await, 2, "positions 6 and 8");

    // The zone moves to 1 and 2, its status says nothing (7), and another spool takes 6.
    let mut moved = h3c("70", 55);
    let ams = &mut moved["print"]["ams"]["ams"][0];
    ams["zone_info"][0]["zone_slots"] = json!([0, 1]);
    ams["zone_info"][1]["zone_slots"] = json!([2, 3, 4, 5, 6, 7, 8]);
    ams["tray"][5] = json!({"id": "5", "tray_type": "PLA", "tray_uuid": TAG_B});
    drying.after_poll(pool, printer, &poll(&moved)).await;
    let present = spots(pool).await;
    assert_eq!(present.len(), 2, "no spot started for the new spool");
    assert!(
        present.iter().all(|spot| spot.present_until.is_some()),
        "both spools are out of the dried positions: {present:?}"
    );
    assert_eq!(runs(pool).await[0].ended_at, None, "the run goes on");
}

#[tokio::test]
async fn a_spool_that_left_keeps_the_temperature_it_dried_at() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut drying = Drying::default();
    drying
        .after_poll(pool, printer, &poll(&h3c("21", 55)))
        .await;
    // The spool in position 8 is taken out in the same report that raises the run to 65 °C.
    let mut hotter = h3c("21", 65);
    hotter["print"]["ams"]["ams"][0]["tray"][7] = json!({"id": "7", "tray_type": ""});
    drying.after_poll(pool, printer, &poll(&hotter)).await;
    let temperatures: Vec<(i32, Option<i32>)> = sqlx::query_as(
        "select position, temperature_celsius from ams_drying_spots order by position",
    )
    .fetch_all(pool)
    .await
    .expect("spots");
    assert_eq!(temperatures, vec![(6, None), (8, Some(55))]);
    assert_eq!(runs(pool).await[0].temperature_celsius, Some(65));
}

#[tokio::test]
async fn a_set_point_change_and_observed_stop_revise_the_same_visit() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut dryer = Drying::default();
    for (status, temperature) in [("21", 55), ("21", 65), ("21", 65), ("40", 65)] {
        dryer
            .after_poll(pool, printer, &poll(&h3c(status, temperature)))
            .await;
    }
    let visits: Vec<_> = published(pool)
        .await
        .into_iter()
        .filter(|visit| visit.position.slot.get() == 6)
        .collect();
    assert_eq!(visits.len(), 3);
    assert!(visits.iter().all(|visit| visit.id == visits[0].id));
    assert_eq!(
        visits
            .iter()
            .map(|visit| (visit.revision.get(), visit.target_celsius.map(u32::from)))
            .collect::<Vec<_>>(),
        [(1, Some(55)), (2, Some(65)), (3, Some(65))],
    );
    assert!(matches!(visits[0].state, DryingState::Open));
    assert!(matches!(visits[1].state, DryingState::Open));
    assert!(matches!(visits[2].state, DryingState::EndedAt(_)));
}

#[tokio::test]
async fn another_ams_in_the_same_holder_does_not_take_over_the_old_ones_run() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut drying = Drying::default();
    drying
        .after_poll(pool, printer, &poll(&h3c("21", 55)))
        .await;
    let mut other = h3c("21", 60);
    other["print"]["ams"]["ams"][0]["sn"] = json!("3H0000000000002");
    drying.after_poll(pool, printer, &poll(&other)).await;
    let recorded = runs(pool).await;
    assert_eq!(recorded.len(), 2, "a run of its own");
    assert!(recorded[0].ended_at.is_some(), "the old unit's run ended");
    assert_eq!(
        (recorded[1].temperature_celsius, recorded[1].ended_at),
        (Some(60), None)
    );
}

#[tokio::test]
async fn an_ams_that_cannot_dry_taking_the_holder_ends_the_old_units_run() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut drying = Drying::default();
    drying
        .after_poll(pool, printer, &poll(&one_spool("1023")))
        .await;
    // An AMS of the first kind (type 1) takes the holder, with the same spool in position 1.
    let mut plain = one_spool("1001");
    let unit = &mut plain["print"]["ams"]["ams"][0];
    unit["sn"] = json!("00600A000000001");
    unit.as_object_mut().expect("unit").remove("dry_setting");
    drying.after_poll(pool, printer, &poll(&plain)).await;
    assert!(
        runs(pool).await[0].ended_at.is_some(),
        "the old unit's run ended"
    );
    assert_eq!(
        open_spots(pool).await,
        0,
        "no time while the other AMS holds it"
    );
}

#[tokio::test]
async fn newly_reported_serial_does_not_relabel_the_original_visit() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let mut drying = Drying::default();
    let mut unnamed = one_spool("1023");
    let unit = &mut unnamed["print"]["ams"]["ams"][0];
    unit.as_object_mut().expect("unit").remove("sn");
    drying.after_poll(pool, printer, &poll(&unnamed)).await;
    drying
        .after_poll(pool, printer, &poll(&one_spool("1023")))
        .await;
    let visits = published(pool).await;
    assert_eq!(visits.len(), 3);
    assert_eq!(visits[0].id, visits[1].id);
    assert_eq!(visits[1].revision.get(), 2);
    assert_eq!(visits[1].position.unit_serial, None);
    assert!(matches!(visits[1].state, DryingState::UncertainAfter(_)));
    assert_ne!(visits[2].id, visits[1].id);
    assert_eq!(
        visits[2].position.unit_serial.as_ref().unwrap().as_ref(),
        "19C06A510600123"
    );
}
