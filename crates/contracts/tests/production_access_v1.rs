mod support;

use std::future::ready;

use prism3d_contracts::host::identity_v1::{
    Caller, CallerAudience, CallerIssuer, IdentityError, ProfileId, bind_caller_audience,
};
use prism3d_contracts::host::production_access_v1::{
    GrantRevision, Operation, ProductionAccess, ProductionAccessError, ProductionAccessGrant,
    ProductionSubmitters, RecordedSubmitter, SubmitterAssignment, SubmitterStatus, VERSION,
    bind_production_access,
};
use prism3d_contracts::machines::MachineId;
use uuid::Uuid;

use support::resolve;

struct Host {
    access: ProductionAccess,
    audience: CallerAudience,
    saved: Option<RecordedSubmitter>,
    allowed_machine: MachineId,
    online: bool,
}

fn reference(revision: u128) -> RecordedSubmitter {
    RecordedSubmitter {
        profile: Uuid::from_u128(1).into(),
        revision: Uuid::from_u128(revision).into(),
    }
}

fn machine(value: u128) -> MachineId {
    Uuid::from_u128(value).into()
}

fn fixture() -> (Host, CallerIssuer, ProductionAccessGrant) {
    let (issuer, audience) = bind_caller_audience();
    let (grant, access) = bind_production_access();
    (
        Host {
            access,
            audience,
            saved: Some(reference(2)),
            allowed_machine: machine(3),
            online: true,
        },
        issuer,
        grant,
    )
}

impl Host {
    fn read(
        &self,
        grant: &ProductionAccessGrant,
    ) -> Result<Option<RecordedSubmitter>, ProductionAccessError> {
        self.access.authorize(grant)?;
        if self.online {
            Ok(self.saved)
        } else {
            Err(ProductionAccessError::Unavailable)
        }
    }
}

impl ProductionSubmitters for Host {
    fn capture_submitter<'a>(
        &'a self,
        grant: &'a ProductionAccessGrant,
        caller: &'a Caller,
    ) -> Operation<'a, RecordedSubmitter> {
        Box::pin(ready((|| {
            self.access.authorize(grant)?;
            let admitted = self.audience.evidence::<Option<ProfileId>>(caller)?;
            let profile = admitted.ok_or(IdentityError::NotAdmitted)?;
            self.read(grant)?
                .filter(|grant| grant.profile == profile)
                .ok_or(IdentityError::NotAdmitted.into())
        })()))
    }

    fn submitter_status<'a>(
        &'a self,
        grant: &'a ProductionAccessGrant,
        submitter: RecordedSubmitter,
    ) -> Operation<'a, SubmitterStatus> {
        Box::pin(ready(self.read(grant).map(|saved| {
            if saved == Some(submitter) {
                SubmitterStatus::Current
            } else {
                SubmitterStatus::Held
            }
        })))
    }

    fn submitter_assignment<'a>(
        &'a self,
        grant: &'a ProductionAccessGrant,
        submitter: RecordedSubmitter,
        machine: MachineId,
    ) -> Operation<'a, SubmitterAssignment> {
        Box::pin(ready(self.read(grant).map(|saved| {
            if saved == Some(submitter) && machine == self.allowed_machine {
                SubmitterAssignment::Eligible
            } else {
                SubmitterAssignment::Refused
            }
        })))
    }
}

#[test]
fn a_recorded_submitter_pair_can_only_be_captured_for_current_admission() {
    let (host, issuer, grant) = fixture();
    let production: &dyn ProductionSubmitters = &host;
    let caller = issuer.issue(Some(ProfileId::from(Uuid::from_u128(1))));
    let actual = resolve(production.capture_submitter(&grant, &caller)).unwrap();
    let RecordedSubmitter { profile, revision } = actual;
    let _: (ProfileId, GrantRevision) = (profile, revision);
    assert_eq!(VERSION, 1_u16);
    assert_eq!(
        (Uuid::from(profile), Uuid::from(revision)),
        (Uuid::from_u128(1), Uuid::from_u128(2))
    );

    let (foreign, _) = bind_caller_audience();
    for caller in [
        issuer.issue(None::<ProfileId>),
        foreign.issue(Some(profile)),
    ] {
        assert_eq!(
            resolve(production.capture_submitter(&grant, &caller)),
            Err(ProductionAccessError::Identity(IdentityError::NotAdmitted))
        );
    }
}

#[test]
fn a_foreign_registration_cannot_probe_submitter_status_or_assignment() {
    let (mut host, _, _) = fixture();
    host.online = false;
    let (foreign, _) = bind_production_access();
    assert_eq!(
        resolve(host.submitter_status(&foreign, reference(2))),
        Err(ProductionAccessError::Forbidden)
    );
    assert_eq!(
        resolve(host.submitter_assignment(&foreign, reference(2), machine(3))),
        Err(ProductionAccessError::Forbidden)
    );
}

#[test]
fn current_grant_is_not_enough_to_assign_a_machine_outside_its_scope() {
    let (host, _, grant) = fixture();
    assert_eq!(
        resolve(host.submitter_assignment(&grant, reference(2), machine(3))),
        Ok(SubmitterAssignment::Eligible)
    );
    assert_eq!(
        resolve(host.submitter_assignment(&grant, reference(2), machine(4))),
        Ok(SubmitterAssignment::Refused)
    );
}

#[test]
fn recovery_does_not_substitute_a_new_grant_for_the_original_version() {
    let (mut host, _, grant) = fixture();
    assert_eq!(
        resolve(host.submitter_status(&grant, reference(2))),
        Ok(SubmitterStatus::Current)
    );
    host.online = false;
    assert_eq!(
        resolve(host.submitter_status(&grant, reference(2))),
        Err(ProductionAccessError::Unavailable)
    );
    host.online = true;
    host.saved = Some(reference(4));
    assert_eq!(
        resolve(host.submitter_status(&grant, reference(2))),
        Ok(SubmitterStatus::Held)
    );
    assert_eq!(
        resolve(host.submitter_assignment(&grant, reference(2), machine(3))),
        Ok(SubmitterAssignment::Refused)
    );
}

#[test]
fn a_verified_missing_profile_keeps_the_submission_on_hold() {
    let (mut host, _, grant) = fixture();
    host.saved = None;
    assert_eq!(
        resolve(host.submitter_status(&grant, reference(2))),
        Ok(SubmitterStatus::Held)
    );
}
