#[path = "host_identity/bootstrap.rs"]
mod bootstrap;
mod support;

use std::time::Duration;

use axum::http::HeaderMap;
use prism3d_contracts::host::identity_v1::{
    Action, Admission, AdmissionTarget, Caller, Identity, IdentityError, JobControl,
    bind_caller_audience,
};
use prism3d_host::LocalIdentity;
use prism3d_identity::cookie::Way;
use prism3d_identity::sign_in::permissions::{self, Access};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use support::{PASSKEY, PROFILE, VERSION, database, host, member, session_headers};
use uuid::Uuid;

const PRINTER: Uuid = Uuid::from_u128(3);

async fn verified_caller(identity: &LocalIdentity, headers: &HeaderMap) -> Caller {
    let (caller, profile) = identity
        .verified_session(headers)
        .await
        .expect("verify session")
        .expect("fixture is signed in");
    assert_eq!(profile, PROFILE.into());
    caller
}

async fn require_sign_in(pool: &PgPool, required: bool) {
    sqlx::query("update sign_in_policy set required=$1")
        .bind(required)
        .execute(pool)
        .await
        .expect("change fixture sign-in policy");
}

#[tokio::test]
async fn caller_from_another_issuer_never_enters_the_registered_audience() {
    let database = database().await;
    let host = host(&database.pool).await;
    let identity = LocalIdentity::new(host.clone());
    let other = LocalIdentity::new(host);
    let (issuer, _) = bind_caller_audience();
    let unverified = issuer.issue(PROFILE);
    let guest = other.verified_guest().await.unwrap().unwrap();
    for caller in [&unverified, &guest] {
        assert_eq!(
            identity.admit(caller, AdmissionTarget::Inventory).await,
            Err(IdentityError::NotAdmitted)
        );
    }
    assert_eq!(
        other
            .clone()
            .admit(&guest, AdmissionTarget::Inventory)
            .await,
        Ok(Admission::Guest)
    );
}

#[tokio::test]
async fn filament_client_admission_requires_a_verified_admin_and_closed_workshop() {
    let database = database().await;
    member(&database.pool, &[]).await;
    let identity = LocalIdentity::new(host(&database.pool).await);
    let headers = session_headers(Way::Passkey(PASSKEY), VERSION);
    let member = verified_caller(&identity, &headers).await;
    assert_eq!(
        identity.admit(&member, AdmissionTarget::Profile).await,
        Ok(Admission::Profile(PROFILE.into()))
    );
    require_sign_in(&database.pool, true).await;
    assert_eq!(
        identity
            .admit(&member, AdmissionTarget::FilamentClients)
            .await,
        Err(IdentityError::Forbidden)
    );
    sqlx::query(
        "update profiles set workshop_role='admin', printer_ids=null, access_version=$1 where id=$2",
    )
    .bind(VERSION + 1)
    .bind(PROFILE)
    .execute(&database.pool)
    .await
    .unwrap();
    let headers = session_headers(Way::Passkey(PASSKEY), VERSION + 1);
    let admin = verified_caller(&identity, &headers).await;
    assert_eq!(
        identity
            .admit(&admin, AdmissionTarget::FilamentClients)
            .await,
        Ok(Admission::Profile(PROFILE.into()))
    );
    require_sign_in(&database.pool, false).await;
    assert_eq!(
        identity
            .admit(&admin, AdmissionTarget::FilamentClients)
            .await,
        Err(IdentityError::Forbidden)
    );
}

#[tokio::test]
async fn explicit_guest_follows_open_mode_but_has_no_profile_or_write_permission() {
    let database = database().await;
    let identity = LocalIdentity::new(host(&database.pool).await);
    let guest = identity.verified_guest().await.unwrap().unwrap();
    assert_eq!(
        identity.admit(&guest, AdmissionTarget::Inventory).await,
        Ok(Admission::Guest)
    );
    assert_eq!(
        identity.admit(&guest, AdmissionTarget::Profile).await,
        Err(IdentityError::NotAdmitted)
    );
    assert_eq!(
        identity
            .admit(&guest, AdmissionTarget::FilamentClients)
            .await,
        Err(IdentityError::Forbidden)
    );
    assert_eq!(
        identity.authorize(&guest, Action::Submit).await,
        Err(IdentityError::Forbidden)
    );
    require_sign_in(&database.pool, true).await;
    assert_eq!(
        identity.authorize(&guest, Action::ViewWorkshop).await,
        Err(IdentityError::NotAdmitted)
    );
    assert!(matches!(identity.verified_guest().await, Ok(None)));
    require_sign_in(&database.pool, false).await;
    assert_eq!(
        identity.authorize(&guest, Action::ViewWorkshop).await,
        Ok(Admission::Guest)
    );
}

#[tokio::test]
async fn a_removed_passkey_revokes_v1_caller_but_legacy_reads_can_downgrade() {
    let database = database().await;
    member(&database.pool, &[PRINTER]).await;
    let identity = LocalIdentity::new(host(&database.pool).await);
    let headers = session_headers(Way::Passkey(PASSKEY), VERSION);
    let caller = verified_caller(&identity, &headers).await;

    sqlx::query("delete from passkeys where id=$1")
        .bind(PASSKEY)
        .execute(&database.pool)
        .await
        .unwrap();

    assert_eq!(
        identity.admit(&caller, AdmissionTarget::Inventory).await,
        Err(IdentityError::NotAdmitted)
    );
    assert_eq!(
        identity.authorize(&caller, Action::ViewWorkshop).await,
        Err(IdentityError::NotAdmitted)
    );
    assert!(matches!(
        identity.verified_session(&headers).await,
        Ok(None)
    ));
    assert_eq!(
        identity.current(&headers).await.unwrap(),
        Some(Access::Guest)
    );
    let mut tx = database.pool.begin().await.unwrap();
    assert_eq!(
        identity
            .hold(&mut tx, &caller, Action::ViewWorkshop)
            .await
            .unwrap(),
        None
    );
    assert!(
        !identity
            .recheck(&headers, &mut tx, Action::ViewWorkshop)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn permission_checks_resolve_printer_scope_and_reject_old_grant_versions() {
    let database = database().await;
    member(&database.pool, &[PRINTER]).await;
    let identity = LocalIdentity::new(host(&database.pool).await);
    let headers = session_headers(Way::Passkey(PASSKEY), VERSION);
    let caller = verified_caller(&identity, &headers).await;
    let permitted = Action::Operate {
        machine: PRINTER.into(),
        job: JobControl::SubmittedBy(PROFILE.into()),
    };
    let outside_scope = Action::Assign {
        machine: Uuid::from_u128(4).into(),
    };
    assert_eq!(
        identity.authorize(&caller, permitted).await,
        Ok(Admission::Profile(PROFILE.into()))
    );
    assert_eq!(
        identity.authorize(&caller, outside_scope).await,
        Err(IdentityError::Forbidden)
    );
    sqlx::query("update profiles set access_version=$1 where id=$2")
        .bind(VERSION + 1)
        .bind(PROFILE)
        .execute(&database.pool)
        .await
        .unwrap();
    assert_eq!(
        identity.authorize(&caller, permitted).await,
        Err(IdentityError::NotAdmitted)
    );
    let new_headers = session_headers(Way::Passkey(PASSKEY), VERSION + 1);
    let caller = verified_caller(&identity, &new_headers).await;
    assert_eq!(
        identity.authorize(&caller, permitted).await,
        Ok(Admission::Profile(PROFILE.into()))
    );
}

#[tokio::test]
async fn scoped_members_can_work_on_their_own_requests_but_not_administer_the_workshop() {
    let database = database().await;
    member(&database.pool, &[PRINTER]).await;
    let identity = LocalIdentity::new(host(&database.pool).await);
    let headers = session_headers(Way::Passkey(PASSKEY), VERSION);
    let caller = verified_caller(&identity, &headers).await;
    let own = PROFILE.into();
    let other = Uuid::from_u128(12).into();
    for action in [
        Action::ViewProduction,
        Action::MaintainInventory,
        Action::Submit,
        Action::Assign {
            machine: PRINTER.into(),
        },
        Action::Personal { owner: own },
        Action::ManageRequest { submitter: own },
        Action::Operate {
            machine: PRINTER.into(),
            job: JobControl::Idle,
        },
    ] {
        assert_eq!(
            identity.authorize(&caller, action).await,
            Ok(Admission::Profile(own)),
            "{action:?}"
        );
    }
    for action in [
        Action::Administer,
        Action::Personal { owner: other },
        Action::ManageRequest { submitter: other },
        Action::Operate {
            machine: PRINTER.into(),
            job: JobControl::Observed,
        },
    ] {
        assert_eq!(
            identity.authorize(&caller, action).await,
            Err(IdentityError::Forbidden),
            "{action:?}"
        );
    }
}

#[tokio::test]
async fn an_unavailable_database_is_not_an_open_guest_decision() {
    let database = database().await;
    let identity = LocalIdentity::new(host(&database.pool).await);
    let guest = identity.verified_guest().await.unwrap().unwrap();
    database.pool.close().await;
    assert_eq!(
        identity.admit(&guest, AdmissionTarget::Inventory).await,
        Err(IdentityError::Unavailable)
    );
    assert!(matches!(
        identity.verified_guest().await,
        Err(sqlx::Error::PoolClosed)
    ));
}

#[tokio::test]
async fn anonymous_workshop_admission_does_not_hold_a_session_grant() {
    let database = database().await;
    let identity = LocalIdentity::new(host(&database.pool).await);
    let guest = identity.verified_guest().await.unwrap().unwrap();
    let action = Action::ViewWorkshop;
    assert_eq!(
        identity.authorize(&guest, action).await,
        Ok(Admission::Guest)
    );

    let mut tx = database.pool.begin().await.unwrap();
    assert!(
        !identity
            .recheck(&HeaderMap::new(), &mut tx, action)
            .await
            .unwrap()
    );
}

#[tokio::test]
async fn an_already_expired_session_is_refused_even_when_the_grant_cannot_be_locked() {
    let database = database().await;
    member(&database.pool, &[PRINTER]).await;
    let identity = LocalIdentity::new(host(&database.pool).await);
    let headers = session_headers(Way::Passkey(PASSKEY), VERSION);
    let mut session = identity.legacy_session(&headers).await.unwrap();
    session.exp = 0;

    // PostgreSQL refuses grant row locks in a read-only transaction.
    let mut tx = database.pool.begin_with("begin read only").await.unwrap();
    assert_eq!(
        permissions::hold_grant(&mut tx, &session, permissions::Action::ViewWorkshop)
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn bundle_recheck_uses_the_callers_sole_database_connection() {
    let database = database().await;
    member(&database.pool, &[PRINTER]).await;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .connect(&database.url)
        .await
        .unwrap();
    let identity = LocalIdentity::new(host(&pool).await);
    let headers = session_headers(Way::Passkey(PASSKEY), VERSION);
    let caller = verified_caller(&identity, &headers).await;
    let legacy = identity.legacy_session(&headers).await.unwrap();
    assert_eq!((legacy.profile_id, legacy.version), (PROFILE, VERSION));
    let action = Action::Assign {
        machine: PRINTER.into(),
    };
    let mut tx = pool.begin().await.unwrap();
    let access = identity.hold(&mut tx, &caller, action).await.unwrap();
    assert_eq!(
        access,
        Some(Access::Member {
            profile: PROFILE,
            version: VERSION,
            printer_ids: Some(vec![PRINTER])
        })
    );
    assert!(
        tokio::time::timeout(
            Duration::from_secs(5),
            identity.recheck(&headers, &mut tx, action)
        )
        .await
        .expect("recheck must use the already held pool connection")
        .unwrap()
    );
}

async fn administrator(pool: &PgPool) -> LocalIdentity {
    member(pool, &[]).await;
    sqlx::query("update profiles set workshop_role='admin', printer_ids=null where id=$1")
        .bind(PROFILE)
        .execute(pool)
        .await
        .unwrap();
    LocalIdentity::new(host(pool).await)
}

#[tokio::test]
async fn a_client_write_holds_the_closed_policy_until_the_owner_finishes() {
    let database = database().await;
    let pool = &database.pool;
    let identity = administrator(pool).await;
    let caller = verified_caller(&identity, &session_headers(Way::Passkey(PASSKEY), VERSION)).await;
    assert!(matches!(
        identity.hold_filament_administration(&caller, true).await,
        Ok(None)
    ));
    require_sign_in(pool, true).await;
    let guard = identity
        .hold_filament_administration(&caller, true)
        .await
        .unwrap()
        .expect("admit the client write with its sign-in policy locked");

    let mut writer = pool.begin().await.unwrap();
    sqlx::query("set local lock_timeout = '50ms'")
        .execute(&mut *writer)
        .await
        .unwrap();
    let blocked = sqlx::query("update sign_in_policy set required=false")
        .execute(&mut *writer)
        .await
        .expect_err("the workshop must stay closed during the client write");
    assert_eq!(
        blocked
            .as_database_error()
            .and_then(|db| db.code())
            .as_deref(),
        Some("55P03")
    );
    writer.rollback().await.unwrap();
    drop(guard);

    require_sign_in(pool, false).await;
    assert_eq!(
        identity
            .admit(&caller, AdmissionTarget::FilamentClients)
            .await,
        Err(IdentityError::Forbidden)
    );
}

#[tokio::test]
async fn client_administration_refuses_an_unverifiable_policy_until_it_returns() {
    let database = database().await;
    let pool = &database.pool;
    let identity = administrator(pool).await;
    let caller = verified_caller(&identity, &session_headers(Way::Passkey(PASSKEY), VERSION)).await;
    let guest = identity.verified_guest().await.unwrap().unwrap();
    assert!(matches!(
        identity.hold_filament_administration(&guest, false).await,
        Ok(None)
    ));
    require_sign_in(pool, true).await;

    sqlx::query("alter table sign_in_policy rename to fixture_policy")
        .execute(pool)
        .await
        .unwrap();
    let error = identity
        .hold_filament_administration(&caller, true)
        .await
        .expect_err("do not permit a client write without the policy");
    assert_eq!(
        error
            .as_database_error()
            .and_then(|db| db.code())
            .as_deref(),
        Some("42P01")
    );
    assert_eq!(
        identity
            .admit(&caller, AdmissionTarget::FilamentClients)
            .await,
        Err(IdentityError::Unavailable)
    );

    sqlx::query("alter table fixture_policy rename to sign_in_policy")
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(
        identity
            .admit(&caller, AdmissionTarget::FilamentClients)
            .await,
        Ok(Admission::Profile(PROFILE.into()))
    );
}
