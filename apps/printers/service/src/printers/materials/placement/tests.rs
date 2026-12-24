use std::{future::Future, num::NonZeroU32, pin::Pin};

use axum::http::HeaderMap;
use prism3d_contracts::host::identity_v1::{
    AdmissionTarget, CallerAudience, Identity, ProfileId, bind_caller_audience,
};
use prism3d_contracts::machines::Position;
use prism3d_contracts::machines::readiness_v1::{PlacementRequirement, bind_filament_placement};

use crate::permissions::Decision;

use super::*;

struct Workshop {
    audience: CallerAudience,
    machine: Uuid,
    pool: PgPool,
}

impl Workshop {
    fn check(&self, caller: &Caller, action: Action) -> Result<Uuid, IdentityError> {
        let profile = *self.audience.evidence::<Uuid>(caller)?;
        if action == Action::MaintainInventory
            || action
                == (Action::Assign {
                    machine: self.machine.into(),
                })
        {
            Ok(profile)
        } else {
            Err(IdentityError::Forbidden)
        }
    }

    async fn hold_grants(
        &self,
        caller: &Caller,
        actions: &[Action],
    ) -> sqlx::Result<Option<(Access, GrantHold)>> {
        let Ok(&profile) = self.audience.evidence::<Uuid>(caller) else {
            return Ok(None);
        };
        let mut guard = self.pool.begin().await?;
        for &action in actions {
            if self.check(caller, action).is_err() {
                return Ok(None);
            }
            let key = match action {
                Action::MaintainInventory => "inventory",
                Action::Assign { .. } => "assign",
                _ => return Ok(None),
            };
            let enabled: bool = sqlx::query_scalar(
                "select enabled from fixture_grants where action = $1 for share",
            )
            .bind(key)
            .fetch_one(&mut *guard)
            .await?;
            if !enabled {
                return Ok(None);
            }
        }
        Ok(Some((
            Access::Admin {
                profile,
                version: 1,
            },
            GrantHold::new(guard),
        )))
    }
}

type Answer<'a> = Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>>;

impl Identity for Workshop {
    fn admit<'a>(&'a self, _: &'a Caller, _: AdmissionTarget) -> Answer<'a> {
        Box::pin(async { Err(IdentityError::NotAdmitted) })
    }

    fn authorize<'a>(&'a self, caller: &'a Caller, action: Action) -> Answer<'a> {
        Box::pin(async move {
            self.check(caller, action)
                .map(|id| Admission::Profile(id.into()))
        })
    }
}

impl Authority for Workshop {
    fn current<'a>(&'a self, _: &'a HeaderMap) -> Decision<'a, Option<Access>> {
        Box::pin(async { Ok(None) })
    }

    fn session<'a>(&'a self, _: &'a HeaderMap) -> Decision<'a, Option<(Caller, ProfileId)>> {
        Box::pin(async { Ok(None) })
    }

    fn hold<'a>(
        &'a self,
        caller: &'a Caller,
        actions: &'a [Action],
    ) -> Decision<'a, Option<(Access, GrantHold)>> {
        Box::pin(self.hold_grants(caller, actions))
    }

    fn recheck<'a>(&'a self, _: &'a HeaderMap, _: Action) -> Decision<'a, Option<GrantHold>> {
        Box::pin(async { Ok(None) })
    }
}

async fn setup() -> (
    test_support::Postgres,
    test_support::Postgres,
    PlacementPort,
    FilamentPlacementGrant,
    Caller,
    PlacementTarget,
) {
    let (db, host) = tokio::join!(test_support::machines_database(), test_support::postgres());
    let machine = Uuid::new_v4();
    sqlx::query("insert into printers (id, name, status) values ($1, 'Test', 'ready')")
        .bind(machine)
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query("create table fixture_grants(action text primary key, enabled bool not null)")
        .execute(&host.pool)
        .await
        .unwrap();
    sqlx::query("insert into fixture_grants values ('inventory', true), ('assign', true)")
        .execute(&host.pool)
        .await
        .unwrap();
    let (issuer, audience) = bind_caller_audience();
    let (grant, access) = bind_filament_placement();
    let port = PlacementPort::new(
        db.pool.clone(),
        Arc::new(Workshop {
            audience,
            machine,
            pool: host.pool.clone(),
        }),
        access,
    );
    let target = PlacementTarget {
        machine: machine.into(),
        position: Position {
            holder: FALLBACK.try_into().unwrap(),
            unit_serial: None,
            slot: NonZeroU32::MIN,
        },
    };
    (db, host, port, grant, issuer.issue(Uuid::new_v4()), target)
}

async fn first_report(tx: &mut PgConnection, target: &PlacementTarget) -> sqlx::Result<()> {
    sqlx::query(
        "insert into printer_positions (printer_id, holder, label, position, loaded, tag_kind, tag)
         values ($1, 'external', 'External', 1, true, 'rfid', 'original')",
    )
    .bind(Uuid::from(target.machine))
    .execute(tx)
    .await?;
    Ok(())
}

#[tokio::test]
async fn a_manual_fallback_holds_first_report_and_both_grants_until_local_rollback() {
    let (db, host, reader, grant, caller, target) = setup().await;
    let review = reader
        .current_placement(&grant, &caller, &target)
        .await
        .unwrap();
    assert_eq!(review.snapshot().state, PlacementState::ManualExternal);
    let check = || PlacementCheck {
        destination: &target,
        reviewed: &review,
        requirement: PlacementRequirement::UnreportedExternal,
    };
    let fence = reader
        .hold_placement(&grant, &caller, check())
        .await
        .unwrap();
    for action in ["inventory", "assign"] {
        let error = sqlx::query("select * from fixture_grants where action = $1 for update nowait")
            .bind(action)
            .execute(&host.pool)
            .await
            .unwrap_err();
        assert_eq!(
            error.as_database_error().unwrap().code().as_deref(),
            Some("55P03")
        );
    }
    let mut report = db.pool.begin().await.unwrap();
    sqlx::query("set local lock_timeout = '50ms'")
        .execute(&mut *report)
        .await
        .unwrap();
    let blocked = first_report(&mut report, &target).await.unwrap_err();
    assert_eq!(
        blocked.as_database_error().unwrap().code().as_deref(),
        Some("55P03")
    );
    report.rollback().await.unwrap();

    let inventory = test_support::postgres().await;
    let mut local = inventory.pool.begin().await.unwrap();
    sqlx::query("create table must_rollback (spool uuid)")
        .execute(&mut *local)
        .await
        .unwrap();
    fence.check_deadline(Instant::now()).unwrap();
    local.rollback().await.unwrap();
    drop(fence);
    let mut report = db.pool.acquire().await.unwrap();
    first_report(&mut report, &target).await.unwrap();
    assert!(matches!(
        reader.hold_placement(&grant, &caller, check()).await,
        Err(PlacementError::Changed)
    ));
}

#[tokio::test]
async fn percent_does_not_invalidate_a_review_but_switching_away_and_back_does() {
    let (db, _host, reader, grant, caller, target) = setup().await;
    first_report(&mut db.pool.acquire().await.unwrap(), &target)
        .await
        .unwrap();
    let review = reader
        .current_placement(&grant, &caller, &target)
        .await
        .unwrap();
    let tag = ReportedTag {
        kind: "rfid".into(),
        value: "ORIGINAL".into(),
    };
    let check = || PlacementCheck {
        destination: &target,
        reviewed: &review,
        requirement: PlacementRequirement::ReportedTag(&tag),
    };
    sqlx::query("update printer_positions set remaining = 75")
        .execute(&db.pool)
        .await
        .unwrap();
    let hold = reader
        .hold_placement(&grant, &caller, check())
        .await
        .unwrap();
    drop(hold);
    for tag in ["second", "original"] {
        sqlx::query("update printer_positions set tag = $1")
            .bind(tag)
            .execute(&db.pool)
            .await
            .unwrap();
    }
    assert!(matches!(
        reader.hold_placement(&grant, &caller, check()).await,
        Err(PlacementError::Changed)
    ));
}

#[tokio::test]
async fn foreign_grants_callers_and_revoked_writes_cannot_get_a_placement_hold() {
    let (_db, host, reader, grant, caller, target) = setup().await;
    let (foreign, _) = bind_filament_placement();
    let (issuer, _) = bind_caller_audience();
    for (grant, caller) in [(&foreign, &caller), (&grant, &issuer.issue(Uuid::new_v4()))] {
        assert!(matches!(
            reader.current_placement(grant, caller, &target).await,
            Err(PlacementError::Forbidden)
        ));
    }
    let review = reader
        .current_placement(&grant, &caller, &target)
        .await
        .unwrap();
    sqlx::query("update fixture_grants set enabled = false where action = 'assign'")
        .execute(&host.pool)
        .await
        .unwrap();
    assert!(matches!(
        reader
            .hold_placement(
                &grant,
                &caller,
                PlacementCheck {
                    destination: &target,
                    reviewed: &review,
                    requirement: PlacementRequirement::Unchanged,
                }
            )
            .await,
        Err(PlacementError::Forbidden)
    ));
}

#[tokio::test]
async fn ams_review_distinguishes_missing_ambiguous_and_unreported_positions() {
    let (db, _host, reader, grant, caller, mut target) = setup().await;
    target.position.holder = "ams:0".try_into().unwrap();
    target.position.unit_serial = Some("serial".try_into().unwrap());
    assert!(matches!(
        reader.current_placement(&grant, &caller, &target).await,
        Err(PlacementError::TargetMissing)
    ));
    sqlx::query(
        "insert into printer_positions (printer_id, holder, unit_id, unit_serial, position)
         values ($1, 'ams:0', 0, 'serial', 1)",
    )
    .bind(Uuid::from(target.machine))
    .execute(&db.pool)
    .await
    .unwrap();
    let empty = reader
        .current_placement(&grant, &caller, &target)
        .await
        .unwrap();
    assert_eq!(
        empty.snapshot().state,
        PlacementState::AttachedAms(PlacementReport::Empty)
    );

    sqlx::query("update printer_positions set unreported = true")
        .execute(&db.pool)
        .await
        .unwrap();
    let unreported = reader
        .current_placement(&grant, &caller, &target)
        .await
        .unwrap();
    assert_eq!(
        unreported.snapshot().state,
        PlacementState::AttachedAms(PlacementReport::Unreported)
    );
    sqlx::query("update printer_positions set ambiguous_holder = true")
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(matches!(
        reader.current_placement(&grant, &caller, &target).await,
        Err(PlacementError::Unavailable)
    ));
    sqlx::query(
        "update printer_positions set ambiguous_holder = false, unit_serial = 'replacement'",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    assert!(matches!(
        reader
            .hold_placement(
                &grant,
                &caller,
                PlacementCheck {
                    destination: &target,
                    reviewed: &unreported,
                    requirement: PlacementRequirement::Unchanged,
                }
            )
            .await,
        Err(PlacementError::Changed)
    ));
}

#[tokio::test]
async fn owner_outage_is_not_a_missing_machine_and_a_pending_writer_refuses_a_hold() {
    let (db, _host, reader, grant, caller, target) = setup().await;
    let review = reader
        .current_placement(&grant, &caller, &target)
        .await
        .unwrap();
    let mut writer = db.pool.begin().await.unwrap();
    first_report(&mut writer, &target).await.unwrap();
    assert!(matches!(
        reader
            .hold_placement(
                &grant,
                &caller,
                PlacementCheck {
                    destination: &target,
                    reviewed: &review,
                    requirement: PlacementRequirement::Unchanged,
                }
            )
            .await,
        Err(PlacementError::Unavailable)
    ));
    writer.rollback().await.unwrap();
    sqlx::query("delete from printers")
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(matches!(
        reader.current_placement(&grant, &caller, &target).await,
        Err(PlacementError::TargetMissing)
    ));
    db.pool.close().await;
    assert!(matches!(
        reader.current_placement(&grant, &caller, &target).await,
        Err(PlacementError::Unavailable)
    ));
}

#[tokio::test]
async fn an_out_of_range_slot_is_missing_not_a_wrapped_position_or_a_store_failure() {
    let (_db, _host, reader, grant, caller, mut target) = setup().await;
    target.position.slot = NonZeroU32::MAX;
    assert!(matches!(
        reader.current_placement(&grant, &caller, &target).await,
        Err(PlacementError::TargetMissing)
    ));
}
