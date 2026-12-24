use serde_json::json;
use uuid::Uuid;

use super::super::{Time, Visit, assisted, store};
use crate::database::Pool;

#[tokio::test]
async fn finishing_a_sqlite_session_records_a_still_present_spools_time() {
    let folder = tempfile::tempdir().unwrap();
    let pool = Pool::connect(None, &folder.path().join("filament.sqlite"))
        .await
        .unwrap();
    pool.migrate().await.unwrap();
    let Pool::Sqlite(db) = &pool else {
        unreachable!("only a SQLite path was configured");
    };
    let place = Uuid::from_u128(1);
    let spool = Uuid::from_u128(2);
    let session = Uuid::from_u128(3);
    let revision = Uuid::from_u128(4);
    let start = "2025-01-02T03:04:05.100001Z";
    let finish = "2025-01-02T03:04:06.599999Z";
    sqlx::query("insert into places (id, code, kind, name) values (?, 'ABC', 'dryer', 'Box')")
        .bind(place)
        .execute(db)
        .await
        .unwrap();
    sqlx::query(
        "insert into spools (id, code, starting_weight_grams, remaining_weight_grams, bought_as)
         values (?, 'A2222', 1000, 1000, 'spool')",
    )
    .bind(spool)
    .execute(db)
    .await
    .unwrap();
    sqlx::query(
        "insert into dryer_sessions
         (id, place_id, revision, started_at, active, target_temperature_celsius, target_seconds)
         values (?, ?, ?, ?, true, 50, 3600)",
    )
    .bind(session)
    .bind(place)
    .bind(revision)
    .bind(start)
    .execute(db)
    .await
    .unwrap();
    sqlx::query("insert into assisted_visits (session_id, spool_id, arrived_at) values (?, ?, ?)")
        .bind(session)
        .bind(spool)
        .bind(start)
        .execute(db)
        .await
        .unwrap();

    let payload = json!({ "revision": revision, "finished_at": finish });
    assisted::finish(
        &pool,
        "ABC",
        session,
        serde_json::from_value(payload).unwrap(),
        None,
    )
    .await
    .unwrap();

    let (participant, elapsed): (Uuid, i64) = sqlx::query_as(
        "select l.spool_id, e.duration_seconds from drying_entries e
         join drying_entry_spools l on e.id = l.drying_entry_id
         where e.automatic_session_id = ?",
    )
    .bind(session)
    .fetch_one(db)
    .await
    .unwrap();
    assert_eq!((participant, elapsed), (spool, 1));
    let dryer =
        serde_json::to_value(store::load(&pool, "ABC", false, None).await.unwrap()).unwrap();
    assert_eq!(dryer["sessions"][0]["status"], "recorded");
    let visits: Vec<Visit> =
        serde_json::from_value(dryer["sessions"][0]["spools"].clone()).unwrap();
    let [visit] = visits.as_slice() else {
        panic!("the finished session should contain one visit");
    };
    assert_eq!(visit.code, "A2222");
    assert_eq!(visit.started_at, start.parse::<Time>().unwrap());
    assert_eq!(visit.ended_at, Some(finish.parse::<Time>().unwrap()));
}
