//! The current snapshot and historical stream have different jobs.

use chrono::TimeDelta;
use prism3d_contracts::machines::materials_v1::{
    ActivePrint, Availability, HolderPresence, ReadError, SlotReport,
};
use prism3d_contracts::recovery_v1::RecoveryWindow;
use std::num::NonZeroU64;

use super::*;

async fn status(pool: &Pool, printer: Uuid, status: &str, job_state: Option<&str>) {
    let mut write = Query::update();
    write
        .table("printers")
        .value("status", status)
        .and_where(Expr::col("id").eq(printer));
    if let Some(state) = job_state {
        write.value("job_state", state);
    }
    query_pool!(pool, write, query_with, execute).unwrap();
}

#[tokio::test]
async fn current_distinguishes_manual_offline_unknown_and_a_display_only_refresh() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let (grant, access) = bind_filament_materials();
    let reader = crate::MaterialsPort::new(pool.clone(), access);
    let current = reader.current(&grant).await.unwrap().remove(0);
    assert_eq!(current.availability, Availability::Unknown);
    assert_eq!(current.holders[0].presence, HolderPresence::AssumedExternal);
    assert!(matches!(
        current.holders[0].slots[0].report,
        SlotReport::Unreported
    ));

    let mut reported = positions_of(&report("PLA"));
    write(pool, printer, &reported).await.unwrap();
    let cursor = reader.read_changes(&grant, None).await.unwrap().next();
    let first = reader.current(&grant).await.unwrap().remove(0);
    reported[0].slot.remaining = Some(73.0);
    write(pool, printer, &reported).await.unwrap();
    status(pool, printer, "ready", Some("paused")).await;
    let current = reader.current(&grant).await.unwrap().remove(0);
    assert_eq!(current.availability, Availability::Online);
    assert_eq!(current.active_print, Some(ActivePrint::Paused));
    let SlotReport::Loaded {
        observed_at,
        details,
    } = &current.holders[0].slots[0].report
    else {
        panic!("loaded AMS slot");
    };
    assert_eq!(details.remaining.map(f64::from), Some(73.0));
    assert!(
        matches!(first.holders[0].slots[0].report, SlotReport::Loaded {
        observed_at: first_seen, .. } if first_seen == *observed_at)
    );
    assert!(
        reader
            .read_changes(&grant, Some(cursor))
            .await
            .unwrap()
            .changes()
            .is_empty()
    );

    status(pool, printer, "unavailable", None).await;
    let last_known = reader.current(&grant).await.unwrap().remove(0);
    assert_eq!(last_known.availability, Availability::Offline);
    assert_eq!(last_known.active_print, None);
    assert_eq!(last_known.holders, current.holders);
}

#[tokio::test]
async fn simultaneous_identical_tags_do_not_prove_either_occupant() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let (grant, access) = bind_filament_materials();
    let reader = crate::MaterialsPort::new(pool.clone(), access);
    let mut positions = positions_of(&report("PLA"));
    positions[1].slot = positions[0].slot.clone();
    write(pool, printer, &positions).await.unwrap();
    let facts = reader.read_changes(&grant, None).await.unwrap();
    assert_eq!(facts.changes().iter().filter(|change| matches!(
        &change.fact, MaterialFact::Occupancy(fact) if fact.state == Occupancy::Loaded { tag: None }
    )).count(), 2);
    assert!(!facts.changes().iter().any(|change| matches!(
        &change.fact, MaterialFact::Occupancy(fact) if matches!(fact.state, Occupancy::Loaded { tag: Some(_) })
    )));
    positions[1].slot.loaded = false;
    write(pool, printer, &positions).await.unwrap();
    let facts = reader
        .read_changes(&grant, Some(facts.next()))
        .await
        .unwrap();
    assert_eq!(facts.changes().len(), 2);
    assert!(
        matches!(&facts.changes()[0].fact, MaterialFact::Occupancy(fact) if fact.state == Occupancy::Empty)
    );
    assert!(
        matches!(&facts.changes()[1].fact, MaterialFact::Occupancy(fact) if matches!(fact.state, Occupancy::Loaded { tag: Some(_) }))
    );
}

#[tokio::test]
async fn two_online_machines_reporting_the_same_unit_do_not_move_it_between_them() {
    let (postgres, first) = database().await;
    let pool = &postgres.pool;
    let second = Uuid::new_v4();
    add_printer(pool, second, "second", None, Some("ready")).await;
    status(pool, first, "ready", None).await;
    let (grant, access) = bind_filament_materials();
    let reader = crate::MaterialsPort::new(pool.clone(), access);
    let positions = positions_of(&report("PLA"));
    write(pool, first, &positions).await.unwrap();
    let cursor = reader.read_changes(&grant, None).await.unwrap().next();
    write(pool, second, &positions).await.unwrap();
    let ambiguous = reader.read_changes(&grant, Some(cursor)).await.unwrap();
    let assemblies: Vec<_> = ambiguous
        .changes()
        .iter()
        .filter_map(|change| match &change.fact {
            MaterialFact::Occupancy(fact) if fact.position.holder.as_ref() == "ams:0" => Some(fact),
            _ => None,
        })
        .collect();
    assert_eq!(assemblies.len(), 4);
    assert!(
        assemblies
            .iter()
            .all(|fact| fact.state == Occupancy::Unreported)
    );

    status(pool, first, "unavailable", None).await;
    write(pool, second, &positions).await.unwrap();
    let resolved = reader
        .read_changes(&grant, Some(ambiguous.next()))
        .await
        .unwrap();
    assert!(resolved.changes().iter().any(|change| matches!(
        &change.fact, MaterialFact::Occupancy(fact) if fact.machine == first.into() && fact.state == Occupancy::Detached
    )));
    assert!(matches!(&resolved.changes().last().unwrap().fact,
        MaterialFact::Occupancy(fact) if fact.machine == second.into() && matches!(fact.state, Occupancy::Loaded { tag: Some(_) })));
}

#[tokio::test]
async fn an_outage_with_an_identical_resumed_report_records_a_gap_not_an_unload() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let (grant, access) = bind_filament_materials();
    let reader = crate::MaterialsPort::new(pool.clone(), access);
    let mut positions = Positions::default();
    let known = poll(&report("PLA"));
    positions.after_poll(pool, printer, &known).await;
    let start = reader.read_changes(&grant, None).await.unwrap().next();
    positions
        .after_poll(pool, printer, &PrinterStatus::unavailable())
        .await;
    positions
        .after_poll(pool, printer, &PrinterStatus::unavailable())
        .await;
    positions.after_poll(pool, printer, &known).await;
    let page = reader.read_changes(&grant, Some(start)).await.unwrap();
    let slot: Vec<_> = page
        .changes()
        .iter()
        .filter_map(|change| match &change.fact {
            MaterialFact::Occupancy(fact)
                if fact.position.holder.as_ref() == "ams:0" && fact.position.slot.get() == 1 =>
            {
                Some(&fact.state)
            }
            _ => None,
        })
        .collect();
    assert!(matches!(
        slot.as_slice(),
        [Occupancy::Unreported, Occupancy::Loaded { tag: Some(_) }]
    ));
}

#[tokio::test]
async fn usage_gets_the_exact_occupancy_fact_even_after_a_percentage_refresh() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let (grant, access) = bind_filament_materials();
    let reader = crate::MaterialsPort::new(pool.clone(), access);
    let mut positions = Positions::default();
    let mut input = report("PLA");
    let first = poll(&input);
    let (accepted, changed) = positions.record(pool, printer, &first, at(123)).await;
    assert!(changed);
    let stamp = accepted.unwrap().into_values().next().unwrap();
    assert_eq!(stamp, at(123));
    let page = reader.read_changes(&grant, None).await.unwrap();
    assert!(page.changes().iter().any(|change| matches!(
        &change.fact, MaterialFact::Occupancy(fact)
            if fact.observed_at == stamp && matches!(fact.state, Occupancy::Loaded { tag: Some(_) })
    )));

    input["print"]["ams"]["ams"][0]["tray"][0]["remain"] = json!(73);
    let refresh = poll(&input);
    let (accepted, changed) = positions.record(pool, printer, &refresh, at(124)).await;
    assert!(changed);
    assert_eq!(accepted.unwrap().into_values().next(), Some(stamp));
    let (accepted, changed) = positions.record(pool, printer, &refresh, at(125)).await;
    assert!(!changed);
    assert_eq!(accepted.unwrap().into_values().next(), Some(stamp));
    assert_eq!(
        reader
            .read_changes(&grant, Some(page.next()))
            .await
            .unwrap()
            .next(),
        page.next()
    );
}

#[tokio::test]
async fn replacing_an_ams_withdraws_the_old_mount_before_offering_positive_occupancy() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let (grant, access) = bind_filament_materials();
    let reader = crate::MaterialsPort::new(pool.clone(), access);
    let mut positions = positions_of(&report("PLA"));
    write(pool, printer, &positions).await.unwrap();
    let cursor = reader.read_changes(&grant, None).await.unwrap().next();
    for row in positions.iter_mut().filter(|row| row.holder == "ams:0") {
        row.unit_serial = Some("replacement".into());
    }
    write(pool, printer, &positions).await.unwrap();
    let page = reader.read_changes(&grant, Some(cursor)).await.unwrap();
    let slot: Vec<_> = page
        .changes()
        .iter()
        .filter_map(|change| match &change.fact {
            MaterialFact::Occupancy(fact)
                if fact.position.holder.as_ref() == "ams:0" && fact.position.slot.get() == 1 =>
            {
                Some(fact)
            }
            _ => None,
        })
        .collect();
    assert_eq!(slot.len(), 2);
    assert_eq!(slot[0].state, Occupancy::Detached);
    assert!(matches!(slot[1].state, Occupancy::Loaded { tag: Some(_) }));
    assert_ne!(slot[0].position.unit_serial, slot[1].position.unit_serial);
    assert_eq!(slot[0].observed_at, slot[1].observed_at);
}

#[tokio::test]
async fn a_failed_publication_rolls_back_the_current_snapshot_and_tail() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let (grant, access) = bind_filament_materials();
    let reader = crate::MaterialsPort::new(pool.clone(), access);
    let start = reader.read_changes(&grant, None).await.unwrap().next();
    refuse_second_change(pool, true).await;
    let observations = positions_of(&report("PLA"));
    let failure = write(pool, printer, &observations).await.unwrap_err();
    let expected = match pool {
        Pool::Postgres(_) => "23514",
        Pool::Sqlite(_) => "1811",
    };
    assert_eq!(
        failure.as_database_error().unwrap().code().as_deref(),
        Some(expected)
    );
    assert_eq!(
        reader
            .read_changes(&grant, Some(start))
            .await
            .unwrap()
            .next(),
        start
    );
    assert_eq!(
        reader.current(&grant).await.unwrap()[0].holders[0].presence,
        HolderPresence::AssumedExternal
    );
    refuse_second_change(pool, false).await;
    write(pool, printer, &observations).await.unwrap();
    assert_eq!(
        reader
            .read_changes(&grant, Some(start))
            .await
            .unwrap()
            .next()
            .position,
        4
    );
}

#[cfg(test)]
async fn refuse_second_change(pool: &Pool, refuse: bool) {
    match pool {
        Pool::Postgres(pool) => sqlx::query(if refuse {
            "alter table machine_material_changes add constraint refuse_publication check (position <> 2)"
        } else {
            "alter table machine_material_changes drop constraint refuse_publication"
        }).execute(pool).await.map(drop),
        Pool::Sqlite(pool) => sqlx::query(if refuse {
            "create trigger refuse_publication before insert on machine_material_changes \
             when new.position = 2 begin select raise(abort, 'fixture refused publication'); end"
        } else {
            "drop trigger refuse_publication"
        }).execute(pool).await.map(drop),
    }.unwrap();
}

#[tokio::test]
async fn history_requires_registration_and_distinguishes_outage_expiry_and_restore() {
    let (postgres, printer) = database().await;
    let pool = &postgres.pool;
    let (grant, access) = bind_filament_materials();
    let (foreign, _) = bind_filament_materials();
    let reader = crate::MaterialsPort::new(pool.clone(), access);
    let origin = reader.read_changes(&grant, None).await.unwrap().next();
    write(pool, printer, &positions_of(&report("PLA")))
        .await
        .unwrap();
    let cursor = reader
        .read_changes(&grant, Some(origin))
        .await
        .unwrap()
        .next();
    let window = RecoveryWindow::new(TimeDelta::days(1), NonZeroU64::MIN).unwrap();
    reader.maintain_history(window).await.unwrap();
    assert_eq!(
        reader.read_changes(&grant, None).await.unwrap().next(),
        cursor
    );
    let expire = Query::update()
        .table("machine_material_changes")
        .value("first_seen_committed_at", DateTime::<Utc>::UNIX_EPOCH)
        .take();
    query_pool!(pool, expire, query_with, execute).unwrap();
    reader.maintain_history(window).await.unwrap();
    assert_eq!(
        reader.read_changes(&grant, Some(origin)).await.unwrap_err(),
        ReadError::CursorExpired
    );
    assert_eq!(
        reader
            .read_changes(&grant, Some(cursor))
            .await
            .unwrap()
            .next(),
        cursor
    );
    let restored = reader.fence_restored_history(cursor.history).await.unwrap();
    assert_eq!(restored.source, cursor.history.source);
    assert_ne!(restored.generation, cursor.history.generation);
    assert_eq!(
        reader.read_changes(&grant, Some(cursor)).await.unwrap_err(),
        ReadError::DifferentHistory
    );
    pool.close().await;
    assert_eq!(
        reader.current(&foreign).await.unwrap_err(),
        ReadError::Forbidden
    );
    assert_eq!(
        reader.read_changes(&grant, Some(cursor)).await.unwrap_err(),
        ReadError::Unavailable
    );
}
