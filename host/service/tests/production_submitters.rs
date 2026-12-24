mod support;

use prism3d_contracts::host::identity_v1::IdentityError;
use prism3d_contracts::host::production_access_v1::{
    ProductionAccessError, ProductionSubmitters, SubmitterAssignment, SubmitterStatus,
    bind_production_access,
};
use prism3d_host::{LocalIdentity, LocalProductionSubmitters};
use prism3d_identity::cookie::Way;
use support::{PASSKEY, PROFILE, VERSION, database, host, member, session_headers};
use uuid::Uuid;

#[tokio::test]
async fn recorded_submitter_requires_its_registration_and_exact_grant_history() {
    let database = database().await;
    let machine = Uuid::from_u128(3);
    member(&database.pool, &[machine]).await;
    let host = host(&database.pool).await;
    let identity = LocalIdentity::new(host.clone());
    let (grant, access) = bind_production_access();
    let (foreign_grant, _) = bind_production_access();
    let port = LocalProductionSubmitters::new(identity.clone(), access, Uuid::from_u128(9));
    let headers = session_headers(Way::Passkey(PASSKEY), VERSION);
    let (caller, _) = identity.verified_session(&headers).await.unwrap().unwrap();
    let guest = identity.verified_guest().await.unwrap().unwrap();

    assert_eq!(
        port.capture_submitter(&grant, &guest).await,
        Err(ProductionAccessError::Identity(IdentityError::Forbidden))
    );
    assert_eq!(
        port.capture_submitter(&foreign_grant, &caller).await,
        Err(ProductionAccessError::Forbidden)
    );
    let recorded = port.capture_submitter(&grant, &caller).await.unwrap();
    assert_eq!(recorded.profile, PROFILE.into());
    assert_eq!(
        port.submitter_status(&grant, recorded).await,
        Ok(SubmitterStatus::Current)
    );
    assert_eq!(
        port.submitter_assignment(&grant, recorded, machine.into())
            .await,
        Ok(SubmitterAssignment::Eligible)
    );
    assert_eq!(
        port.submitter_assignment(&grant, recorded, Uuid::from_u128(4).into())
            .await,
        Ok(SubmitterAssignment::Refused)
    );

    let (restored_grant, restored_access) = bind_production_access();
    let restored = LocalProductionSubmitters::new(identity, restored_access, Uuid::from_u128(10));
    assert_eq!(
        restored.submitter_status(&restored_grant, recorded).await,
        Ok(SubmitterStatus::Held)
    );

    support::fixture_query!(
        execute,
        &database.pool,
        "update profiles set access_version=access_version+1 where id=$1",
        PROFILE,
    )
    .unwrap();
    assert_eq!(
        port.submitter_status(&grant, recorded).await,
        Ok(SubmitterStatus::Held)
    );
    assert_eq!(
        port.submitter_assignment(&grant, recorded, machine.into())
            .await,
        Ok(SubmitterAssignment::Refused)
    );
    support::close(&database.pool).await;
    assert_eq!(
        port.submitter_status(&grant, recorded).await,
        Err(ProductionAccessError::Unavailable)
    );
}

#[tokio::test]
async fn a_host_behind_its_peer_does_not_reinstate_recorded_authority() {
    let (current, older) = tokio::join!(database(), database());
    let machine = Uuid::from_u128(3);
    member(&current.pool, &[machine]).await;
    member(&older.pool, &[machine]).await;
    let history = Uuid::from_u128(9);
    let identity = LocalIdentity::new(host(&current.pool).await);
    let (grant, access) = bind_production_access();
    let port = LocalProductionSubmitters::new(identity.clone(), access, history);
    let caller_for = async |version| {
        let headers = session_headers(Way::Passkey(PASSKEY), version);
        identity
            .verified_session(&headers)
            .await
            .unwrap()
            .unwrap()
            .0
    };
    let original = port
        .capture_submitter(&grant, &caller_for(VERSION).await)
        .await
        .unwrap();

    support::fixture_query!(
        execute,
        &current.pool,
        "update profiles set access_version=access_version+1 where id=$1",
        PROFILE,
    )
    .unwrap();
    let newer = port
        .capture_submitter(&grant, &caller_for(VERSION + 1).await)
        .await
        .unwrap();
    assert_eq!(
        port.submitter_status(&grant, newer).await,
        Ok(SubmitterStatus::Current)
    );

    // The surviving peer's newer grant is not part of the older Host image.
    let restored_identity = LocalIdentity::new(host(&older.pool).await);
    let (same_grant, access) = bind_production_access();
    let behind = LocalProductionSubmitters::new(restored_identity.clone(), access, history);
    assert_eq!(
        behind.submitter_status(&same_grant, newer).await,
        Ok(SubmitterStatus::Held)
    );

    // On confirmed divergence the recovery layer supplies a new history ID.
    // Equal profile IDs and counters still do not reinstate old authority.
    let (diverged_grant, access) = bind_production_access();
    let diverged = LocalProductionSubmitters::new(restored_identity, access, Uuid::from_u128(10));
    assert_eq!(
        diverged.submitter_status(&diverged_grant, original).await,
        Ok(SubmitterStatus::Held)
    );
    assert_eq!(
        diverged
            .submitter_assignment(&diverged_grant, newer, machine.into())
            .await,
        Ok(SubmitterAssignment::Refused)
    );
}
