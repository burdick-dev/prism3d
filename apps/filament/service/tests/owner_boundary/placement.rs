use std::{num::NonZeroU32, sync::Arc, time::Instant};

use filament_service::{Database, inventory::Owner};
use prism3d_contracts::{
    filament::stock_v1::{
        ConfirmPlacement, MachinePlacementWriter, Placement, PlacementError, PlacementExpectation,
        PlacementIntent, PlacementResult, SlotStockReader, SpoolId,
    },
    host::identity_v1::{Caller, IdentityError},
    machines::{
        materials_v1::{Availability, CurrentMachine, HolderKind, HolderPresence, SlotReport},
        readiness_v1::{self as review, PlacementReader},
    },
};
use tokio::sync::Mutex;
use uuid::Uuid;

use super::{Fixture, Subject, at, known_tag, source, spool};
use crate::owner_sql;

#[tokio::test]
async fn confirming_a_reported_tag_replaces_the_occupant_and_keeps_its_home() {
    let case = PlacementCase::ams().await;
    let db = &case.fixture.db.pool;
    let chosen = spool(db, 800).await;
    let displaced = spool(db, 600).await;
    let home = home(db).await;
    owner_sql!(
        db,
        sqlx::query(
            "update spools set place_id = $2, position = 2, home_place_id = $3 where id = $1"
        )
        .bind(displaced)
        .bind(Uuid::from(case.destination.place))
        .bind(home),
        execute
    )
    .unwrap();

    let command = case.command(
        chosen,
        &[displaced],
        PlacementIntent::LinkTag(source::tag()),
    );
    assert_eq!(
        case.confirm(&command).await,
        Ok(PlacementResult {
            placed: case.destination,
            displaced: vec![displaced.into()],
        })
    );
    assert_eq!(
        location(db, chosen).await.0,
        Some(case.destination.place.into())
    );
    assert_eq!(location(db, displaced).await, (None, Some(home)));
    let stock = case
        .owner
        .resolve_slot(&case.fixture.caller(), &case.target)
        .await
        .unwrap();
    assert_eq!(stock.tagged.unwrap().spool, chosen.into());
    assert_eq!(
        stock
            .placed
            .iter()
            .map(|spool| spool.spool)
            .collect::<Vec<_>>(),
        [chosen.into()]
    );
}

#[tokio::test]
async fn the_review_cannot_overwrite_new_local_occupants_or_bypass_assignment_permission() {
    let case = PlacementCase::ams().await;
    let db = &case.fixture.db.pool;
    let chosen = spool(db, 800).await;
    let occupant = spool(db, 600).await;
    let command = case.command(chosen, &[], PlacementIntent::PlaceOnly);
    owner_sql!(
        db,
        sqlx::query("update spools set place_id = $2, position = 2 where id = $1")
            .bind(occupant)
            .bind(Uuid::from(case.destination.place)),
        execute
    )
    .unwrap();
    assert_eq!(case.confirm(&command).await, Err(PlacementError::Changed));
    let updated = case.command(chosen, &[occupant], PlacementIntent::PlaceOnly);
    case.fixture.refuse_assignment(case.target.machine);
    assert_eq!(
        case.confirm(&updated).await,
        Err(PlacementError::Identity(IdentityError::Forbidden))
    );
    assert_eq!(location(db, chosen).await, (None, None));
    assert_eq!(
        location(db, occupant).await.0,
        Some(case.destination.place.into())
    );
}

#[tokio::test]
async fn a_transfer_checks_the_former_place_and_the_still_unreported_external_holder() {
    let subject = Subject::new();
    let mut machine = subject.current(at(2));
    let holder = &mut machine.holders[0];
    holder.key = "external:0".try_into().unwrap();
    holder.presence = HolderPresence::AssumedExternal;
    holder.kind = HolderKind::External { label: None };
    holder.slots[0].report = SlotReport::Unreported;
    let mut target = subject.target();
    target.position.holder = holder.key.clone();
    target.position.unit_serial = None;
    let case = PlacementCase::new(machine, target, review::PlacementState::ManualExternal).await;
    let db = &case.fixture.db.pool;
    let chosen = spool(db, 800).await;
    let former = home(db).await;
    owner_sql!(
        db,
        sqlx::query("update spools set place_id = $2 where id = $1")
            .bind(chosen)
            .bind(former),
        execute
    )
    .unwrap();

    let wrong = case.command(
        chosen,
        &[],
        PlacementIntent::TransferFrom(Uuid::nil().into()),
    );
    assert_eq!(case.confirm(&wrong).await, Err(PlacementError::Changed));
    assert_eq!(location(db, chosen).await, (Some(former), None));

    let reviewed = case.command(chosen, &[], PlacementIntent::TransferFrom(former.into()));
    assert_eq!(
        case.confirm(&reviewed).await,
        Ok(PlacementResult {
            placed: case.destination,
            displaced: vec![]
        })
    );
    assert_eq!(
        case.owner
            .resolve_slot(&case.fixture.caller(), &case.target)
            .await
            .unwrap()
            .placed[0]
            .spool,
        chosen.into()
    );

    case.port.current.lock().await.state =
        review::PlacementState::AttachedExternal(review::PlacementReport::Empty);
    assert_eq!(
        case.confirm(&reviewed).await,
        Err(PlacementError::Machines(review::PlacementError::Changed))
    );
}

#[tokio::test]
async fn a_removed_candidate_or_already_claimed_tag_cannot_move_stock() {
    let case = PlacementCase::ams().await;
    let db = &case.fixture.db.pool;
    let chosen = spool(db, 800).await;
    let tagged = spool(db, 600).await;
    let removed = spool(db, 400).await;
    known_tag(db, tagged, at(1)).await;
    owner_sql!(db, |time| sqlx::query("update spools set archived_at = $2, removed_at = $2, remaining_weight_grams = 0 where id = $1")
        .bind(removed)
        .bind(time(at(1))), execute)
        .unwrap();
    for (candidate, expected) in [
        (removed, PlacementError::Missing),
        (tagged, PlacementError::Refused),
        (chosen, PlacementError::Changed),
    ] {
        let command = case.command(candidate, &[], PlacementIntent::LinkTag(source::tag()));
        assert_eq!(case.confirm(&command).await, Err(expected));
        assert_eq!(location(db, candidate).await, (None, None));
    }
    let stock = case
        .owner
        .resolve_slot(&case.fixture.caller(), &case.target)
        .await
        .unwrap();
    assert_eq!(stock.tagged.unwrap().spool, tagged.into());
    assert_eq!(stock.placed, []);
}

#[tokio::test]
async fn a_failed_move_rolls_back_the_tag_link_and_can_be_retried() {
    let case = PlacementCase::ams().await;
    let db = &case.fixture.db.pool;
    let chosen = spool(db, 800).await;
    let command = case.command(chosen, &[], PlacementIntent::LinkTag(source::tag()));
    // Inject a failed history write after the tag link, on this fixture's database only.
    reject_moves(db, true).await;
    assert_eq!(
        case.confirm(&command).await,
        Err(PlacementError::Unavailable)
    );
    assert_eq!(location(db, chosen).await, (None, None));
    assert_eq!(
        case.owner
            .resolve_slot(&case.fixture.caller(), &case.target)
            .await
            .unwrap()
            .tagged,
        None
    );
    reject_moves(db, false).await;
    assert_eq!(
        case.confirm(&command).await,
        Ok(PlacementResult {
            placed: case.destination,
            displaced: vec![]
        })
    );
}

async fn reject_moves(db: &Database, enabled: bool) {
    let statement = match (db, enabled) {
        (Database::Postgres(_), true) => {
            "alter table spool_events add constraint reject_moves check (kind <> 'moved')"
        }
        (Database::Postgres(_), false) => "alter table spool_events drop constraint reject_moves",
        (Database::Sqlite(_), true) => {
            "create trigger reject_moves before insert on spool_events
             when new.kind = 'moved' begin select raise(abort, 'injected move failure'); end"
        }
        (Database::Sqlite(_), false) => "drop trigger reject_moves",
    };
    owner_sql!(db, sqlx::query(statement), execute).unwrap();
}

#[tokio::test]
async fn a_destination_whose_local_capacity_no_longer_fits_refuses_the_move() {
    let case = PlacementCase::ams().await;
    let db = &case.fixture.db.pool;
    let chosen = spool(db, 800).await;
    let command = case.command(chosen, &[], PlacementIntent::PlaceOnly);
    owner_sql!(
        db,
        sqlx::query("update places set position_count = 1 where id = $1")
            .bind(Uuid::from(case.destination.place)),
        execute
    )
    .unwrap();
    assert_eq!(case.confirm(&command).await, Err(PlacementError::Refused));
    assert_eq!(location(db, chosen).await, (None, None));
}

struct PlacementCase {
    fixture: Fixture,
    owner: Owner,
    target: review::PlacementTarget,
    destination: Placement,
    port: Arc<PlacementPort>,
    reviewed: review::PlacementReview,
}

impl PlacementCase {
    async fn ams() -> Self {
        let subject = Subject::new();
        let mut machine = subject.current(at(2));
        let holder = &mut machine.holders[0];
        let mut slot = holder.slots[0].clone();
        slot.position = NonZeroU32::new(2).unwrap();
        if let HolderKind::Ams { positions, .. } = &mut holder.kind {
            *positions = slot.position;
        }
        let mut target = subject.target();
        target.position.slot = slot.position;
        holder.slots.push(slot);
        let state = review::PlacementState::AttachedAms(review::PlacementReport::Loaded {
            tag: Some(source::tag()),
        });
        Self::new(machine, target, state).await
    }

    async fn new(
        machine: CurrentMachine,
        target: review::PlacementTarget,
        state: review::PlacementState,
    ) -> Self {
        let fixture = Fixture::new().await;
        fixture.source.set_current(machine);
        let (grant, access) = review::bind_filament_placement();
        let port = Arc::new(PlacementPort {
            access,
            current: Arc::new(Mutex::new(review::PlacementSnapshot {
                target: target.clone(),
                configuration: Uuid::new_v4().into(),
                revision: Uuid::new_v4().into(),
                availability: Availability::Online,
                state,
            })),
        });
        let caller = fixture.caller();
        let reviewed = port
            .current_placement(&grant, &caller, &target)
            .await
            .unwrap();
        let receiver = fixture.receiver_with_placement(port.clone(), grant);
        receiver.catch_up(&fixture.db.pool).await.unwrap();
        let owner = fixture.owner(Some(Arc::new(receiver)));
        let destination = owner
            .resolve_slot(&caller, &target)
            .await
            .unwrap()
            .place
            .unwrap();
        Self {
            fixture,
            owner,
            target,
            destination,
            port,
            reviewed,
        }
    }

    fn command(
        &self,
        spool: Uuid,
        occupants: &[Uuid],
        intent: PlacementIntent,
    ) -> ConfirmPlacement<'_> {
        ConfirmPlacement {
            spool: spool.into(),
            reviewed: &self.reviewed,
            expected: PlacementExpectation {
                destination: self.destination,
                occupants: occupants.iter().copied().map(SpoolId::from).collect(),
            },
            intent,
        }
    }

    async fn confirm(
        &self,
        command: &ConfirmPlacement<'_>,
    ) -> Result<PlacementResult, PlacementError> {
        self.owner
            .confirm_placement(&self.fixture.caller(), command)
            .await
    }
}

// Only the neighboring owner's evidence is simulated; it still enforces the
// registered grant, review equality and intent, and holds the snapshot lock.
struct PlacementPort {
    access: review::MachinesPlacementAccess,
    current: Arc<Mutex<review::PlacementSnapshot>>,
}

impl PlacementReader for PlacementPort {
    fn current_placement<'a>(
        &'a self,
        grant: &'a review::FilamentPlacementGrant,
        _: &'a Caller,
        target: &'a review::PlacementTarget,
    ) -> review::PlacementOperation<'a, review::PlacementReview> {
        Box::pin(async move {
            self.access.authorize(grant)?;
            let snapshot = self.current.lock().await;
            if &snapshot.target != target {
                return Err(review::PlacementError::TargetMissing);
            }
            self.access.review(snapshot.clone(), Instant::now())
        })
    }

    fn hold_placement<'a>(
        &'a self,
        grant: &'a review::FilamentPlacementGrant,
        _: &'a Caller,
        check: review::PlacementCheck<'a>,
    ) -> review::PlacementOperation<'a, review::PlacementHold> {
        Box::pin(async move {
            self.access.authorize(grant)?;
            let guard = self.current.clone().lock_owned().await;
            let snapshot = guard.clone();
            self.access
                .fence(check, Some(&snapshot), Instant::now(), guard)
        })
    }
}

async fn location(db: &Database, spool: Uuid) -> (Option<Uuid>, Option<Uuid>) {
    owner_sql!(
        db,
        sqlx::query_as("select place_id, home_place_id from spools where id = $1").bind(spool),
        fetch_one
    )
    .unwrap()
}

async fn home(db: &Database) -> Uuid {
    owner_sql!(
        db,
        sqlx::query_scalar(
            "insert into places (id, kind, name, column_count, row_count, code)
             values ($1, 'shelf', 'Test shelf', 1, 1, 'HME') returning id",
        )
        .bind(Uuid::new_v4()),
        fetch_one
    )
    .unwrap()
}
