use std::num::NonZeroU64;

use filament_service::Database;
use prism3d_contracts::{
    filament::drying_v1::{
        DryingReadError, DryingReader, DryingResultId, DryingSource, DryingSubject, Participation,
        ParticipationEnd, ReviewReason,
    },
    host::identity_v1::{IdentityError, bind_caller_audience},
    machines::materials_v1::{AmsDryingInterval, DryingState, MaterialFact, Occupancy},
    observations::measurements_v1::Finite,
};
use uuid::Uuid;

use super::{Fixture, Subject, at, spool};
use crate::owner_sql;

#[tokio::test]
async fn manual_drying_is_scoped_to_its_place_and_participants_with_no_measured_peak() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let dryer = place(db, "DRY").await;
    let participant = spool(db, 750).await;
    let other = spool(db, 750).await;
    let insert = "insert into drying_entries
        (id, place_id, started_at, temperature_celsius, duration_seconds)
        values ($3, $1, $2, 48, 3600) returning id";
    let id: Uuid = owner_sql!(
        db,
        |time| sqlx::query_scalar(insert)
            .bind(dryer)
            .bind(time(at(5)))
            .bind(Uuid::new_v4()),
        fetch_one
    )
    .unwrap();
    associate(db, id, participant).await;
    let id = DryingResultId::Entry(id.into());
    let owner = fixture.owner(None);
    let caller = fixture.guest();
    let result = owner
        .result(&caller, DryingSubject::Place(dryer.into()), id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(result.source, DryingSource::Manual);
    assert_eq!(
        result.participation,
        Participation {
            started_at: at(5),
            end: ParticipationEnd::CompletedAt(at(3605)),
        }
    );
    assert_eq!(
        result.conditions.manual_celsius,
        Some(48.try_into().unwrap())
    );
    assert_eq!(result.conditions.target_celsius, None);
    assert_eq!(result.conditions.measured_peak_celsius, None);
    assert_eq!(result.review, None);
    assert_eq!(
        owner
            .result(&caller, DryingSubject::Spool(participant.into()), id)
            .await,
        Ok(Some(result))
    );
    assert_eq!(
        owner
            .result(&caller, DryingSubject::Spool(other.into()), id)
            .await,
        Ok(None)
    );
    let unadmitted = bind_caller_audience().0.issue(());
    assert_eq!(
        owner
            .result(&unadmitted, DryingSubject::Place(dryer.into()), id)
            .await,
        Err(DryingReadError::Identity(IdentityError::NotAdmitted))
    );
}

#[tokio::test]
async fn an_assisted_visit_uses_actual_participation_and_changes_revision_when_measurements_are_corrected()
 {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let dryer = place(db, "DRY").await;
    let participant = spool(db, 750).await;
    let (session, entry) = assisted_visit(db, dryer).await;
    associate(db, entry, participant).await;
    let id = DryingResultId::Entry(entry.into());
    let owner = fixture.owner(None);
    let caller = fixture.caller();
    let subject = DryingSubject::Spool(participant.into());
    let before = owner.result(&caller, subject, id).await.unwrap().unwrap();
    assert_eq!(before.source, DryingSource::Assisted(session.into()));
    assert_eq!(
        before.participation,
        Participation {
            started_at: at(60),
            end: ParticipationEnd::CompletedAt(at(1860)),
        }
    );
    assert_eq!(
        before.conditions.target_celsius,
        Some(60.try_into().unwrap())
    );
    assert_eq!(before.conditions.target_seconds, NonZeroU64::new(7200));
    assert_eq!(before.conditions.manual_celsius, None);
    assert_eq!(before.conditions.measured_peak_celsius, Finite::new(52.5));
    assert_eq!(before.conditions.measured_peak_watts, Finite::new(95.0));
    assert_eq!(before.conditions.measured_energy_kwh, Finite::new(0.15));
    owner_sql!(
        db,
        sqlx::query(
            "update dryer_sessions set peak_temperature_celsius = 54, revision = $2 where id = $1"
        )
        .bind(session)
        .bind(Uuid::new_v4()),
        execute
    )
    .unwrap();
    let after = owner.result(&caller, subject, id).await.unwrap().unwrap();
    assert_eq!(after.id, before.id);
    assert_ne!(after.revision, before.revision);
    assert_eq!(after.participation, before.participation);
    assert_eq!(after.conditions.measured_peak_celsius, Finite::new(54.0));
}

async fn assisted_visit(db: &Database, dryer: Uuid) -> (Uuid, Uuid) {
    let insert_session = "insert into dryer_sessions
        (id, place_id, started_at, ended_at, target_temperature_celsius,
         target_seconds, peak_temperature_celsius, peak_watts, energy_kwh)
        values ($4, $1, $2, $3, 60, 7200, 52.5, 95, 0.15) returning id";
    let session = owner_sql!(
        db,
        |time| sqlx::query_scalar(insert_session)
            .bind(dryer)
            .bind(time(at(0)))
            .bind(time(at(3600)))
            .bind(Uuid::new_v4()),
        fetch_one
    )
    .unwrap();
    let insert_entry = "insert into drying_entries
        (id, place_id, started_at, duration_seconds, automatic_session_id, automatic_end)
        values ($5, $1, $2, 1800, $3, $4) returning id";
    let entry = owner_sql!(
        db,
        |time| sqlx::query_scalar(insert_entry)
            .bind(dryer)
            .bind(time(at(60)))
            .bind(session)
            .bind(time(at(1860)))
            .bind(Uuid::new_v4()),
        fetch_one
    )
    .unwrap();
    (session, entry)
}

#[tokio::test]
async fn an_unassigned_automatic_session_is_a_place_review_without_any_spool_history() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let dryer = place(db, "DRY").await;
    let another_dryer = place(db, "DR2").await;
    let participant = spool(db, 750).await;
    let insert = "insert into dryer_sessions
        (id, place_id, detected_start, started_at, ended_at, peak_watts, reason)
        values ($4, $1, $2, $2, $3, 75, 'unassigned') returning id";
    let session: Uuid = owner_sql!(
        db,
        |time| sqlx::query_scalar(insert)
            .bind(dryer)
            .bind(time(at(0)))
            .bind(time(at(3600)))
            .bind(Uuid::new_v4()),
        fetch_one
    )
    .unwrap();
    let owner = fixture.owner(None);
    let caller = fixture.caller();
    let id = DryingResultId::SessionReview(session.into());
    let found = owner
        .result(&caller, DryingSubject::Place(dryer.into()), id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(found.source, DryingSource::Automatic(session.into()));
    assert_eq!(
        found.participation.end,
        ParticipationEnd::CompletedAt(at(3600))
    );
    assert_eq!(found.review, Some(ReviewReason::Unassigned));
    assert_eq!(found.conditions.measured_peak_watts, Finite::new(75.0));
    assert_eq!(found.conditions.measured_energy_kwh, None);
    assert_eq!(
        owner
            .result(&caller, DryingSubject::Place(another_dryer.into()), id)
            .await,
        Ok(None)
    );
    assert_eq!(
        owner
            .result(&caller, DryingSubject::Spool(participant.into()), id)
            .await,
        Ok(None)
    );
}

#[tokio::test]
async fn an_interrupted_assisted_review_does_not_invent_an_end_or_hide_missing_evidence() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let dryer = place(db, "DRY").await;
    let session: Uuid = owner_sql!(
        db,
        |time| sqlx::query_scalar(
            "insert into dryer_sessions(id, place_id, started_at, last_reading, target_seconds,
             target_temperature_celsius, reason)
         values ($4, $1, $2, $3, 7200, 55, 'interrupted') returning id",
        )
        .bind(dryer)
        .bind(time(at(0)))
        .bind(time(at(90)))
        .bind(Uuid::new_v4()),
        fetch_one
    )
    .unwrap();
    let id = DryingResultId::SessionReview(session.into());
    let subject = DryingSubject::Place(dryer.into());
    let owner = fixture.owner(None);
    let caller = fixture.caller();
    let found = owner.result(&caller, subject, id).await.unwrap().unwrap();
    assert_eq!(found.source, DryingSource::Assisted(session.into()));
    assert_eq!(
        found.participation.end,
        ParticipationEnd::InterruptedAfter(at(90))
    );
    assert_eq!(found.review, Some(ReviewReason::Interrupted));
    assert_eq!(found.conditions.target_seconds, NonZeroU64::new(7200));
    owner_sql!(
        db,
        sqlx::query("update dryer_sessions set last_reading = null where id = $1").bind(session),
        execute
    )
    .unwrap();
    assert_eq!(
        owner.result(&caller, subject, id).await,
        Err(DryingReadError::Unavailable)
    );
    fixture.db.close().await;
    assert_eq!(
        owner.result(&caller, subject, id).await,
        Err(DryingReadError::Unavailable)
    );
}

#[tokio::test]
async fn an_open_ams_interval_without_a_historical_occupant_is_visible_only_by_place() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let subject = Subject::new();
    let unrelated = spool(db, 750).await;
    fixture.source.set_current(subject.current(at(2)));
    let mut observed = subject.occupied(at(2));
    observed.state = Occupancy::Loaded { tag: None };
    fixture.source.occupancy(observed);
    let interval = AmsDryingInterval {
        id: Uuid::new_v4().into(),
        revision: NonZeroU64::MIN,
        run: Uuid::new_v4().into(),
        machine: subject.machine,
        position: subject.target().position,
        unit_name: "AMS A".into(),
        tag: None,
        present_from: at(2),
        state: DryingState::Open,
        target_celsius: None,
    };
    fixture
        .source
        .material(MaterialFact::AmsDrying(interval.clone()));
    fixture.receiver().catch_up(db).await.unwrap();
    let (id, place): (Uuid, Uuid) = owner_sql!(
        db,
        sqlx::query_as("select id, place_id from drying_entries where ams_spot_id = $1")
            .bind(Uuid::from(interval.id)),
        fetch_one
    )
    .unwrap();
    let id = DryingResultId::Entry(id.into());
    let owner = fixture.owner(None);
    let caller = fixture.caller();
    let found = owner
        .result(&caller, DryingSubject::Place(place.into()), id)
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(found.source, DryingSource::Ams { run, interval: recorded, revision, .. }
        if run == interval.run && recorded == interval.id && revision == NonZeroU64::MIN)
    );
    assert_eq!(found.participation.end, ParticipationEnd::Ongoing);
    assert_eq!(found.review, Some(ReviewReason::Unassigned));
    assert_eq!(
        owner
            .result(&caller, DryingSubject::Spool(unrelated.into()), id)
            .await,
        Ok(None)
    );
}

async fn place(db: &Database, code: &str) -> Uuid {
    owner_sql!(
        db,
        sqlx::query_scalar(
            "insert into places (id, kind, name, code)
             values ($1, 'dryer', 'Test dryer', $2) returning id"
        )
        .bind(Uuid::new_v4())
        .bind(code),
        fetch_one
    )
    .unwrap()
}

async fn associate(db: &Database, entry: Uuid, spool: Uuid) {
    owner_sql!(
        db,
        sqlx::query("insert into drying_entry_spools (drying_entry_id, spool_id) values ($1, $2)")
            .bind(entry)
            .bind(spool),
        execute
    )
    .unwrap();
}
