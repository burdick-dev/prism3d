mod support;

use std::future::{Future, ready};
use std::pin::Pin;

use prism3d_contracts::host::identity_v1::{
    Action, Admission, AdmissionTarget, Caller, CallerAudience, CallerIssuer, Identity,
    IdentityError, JobControl, ProfileId, VERSION, bind_caller_audience,
};
use prism3d_contracts::machines::MachineId;
use uuid::Uuid;

use support::resolve;

#[derive(Clone, Copy)]
enum IngressEvidence {
    Guest,
    Session { profile: ProfileId, version: u64 },
}

struct Host {
    audience: CallerAudience,
    required: bool,
    available: bool,
    version: u64,
}

fn host() -> (CallerIssuer, Host) {
    let (issuer, audience) = bind_caller_audience();
    (
        issuer,
        Host {
            audience,
            required: false,
            available: true,
            version: 1,
        },
    )
}

fn profile() -> ProfileId {
    Uuid::from_u128(7).into()
}

impl Host {
    fn verified(&self, caller: &Caller) -> Result<Admission, IdentityError> {
        let evidence = self.audience.evidence::<IngressEvidence>(caller)?;
        if !self.available {
            return Err(IdentityError::Unavailable);
        }
        match *evidence {
            IngressEvidence::Guest if !self.required => Ok(Admission::Guest),
            IngressEvidence::Session { profile, version } if self.version == version => {
                Ok(Admission::Profile(profile))
            }
            IngressEvidence::Session { .. } | IngressEvidence::Guest => {
                Err(IdentityError::NotAdmitted)
            }
        }
    }
}

impl Identity for Host {
    fn admit<'a>(
        &'a self,
        caller: &'a Caller,
        target: AdmissionTarget,
    ) -> Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(ready(self.verified(caller).and_then(|admission| {
            match (target, admission) {
                (AdmissionTarget::Inventory, _)
                | (AdmissionTarget::Profile, Admission::Profile(_)) => Ok(admission),
                (AdmissionTarget::Profile, Admission::Guest) => Err(IdentityError::NotAdmitted),
                // The fixture has no Admin.
                (AdmissionTarget::FilamentClients, _) => Err(IdentityError::Forbidden),
            }
        })))
    }

    fn authorize<'a>(
        &'a self,
        caller: &'a Caller,
        action: Action,
    ) -> Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(ready(self.verified(caller).and_then(|admission| {
            // This stand-in gives a profile access to its own records, not another
            // policy implementation or a claim about authorization in the app.
            if matches!(action, Action::ViewWorkshop)
                || matches!(action, Action::Personal { owner } if admission == Admission::Profile(owner))
            {
                Ok(admission)
            } else {
                Err(IdentityError::Forbidden)
            }
        })))
    }
}

#[test]
fn opaque_caller_is_bound_to_its_registered_audience_and_private_evidence() {
    let (issuer, host) = host();
    let who = IngressEvidence::Session {
        profile: profile(),
        version: 1,
    };
    let (other, _) = bind_caller_audience();
    for untrusted in [other.issue(who), issuer.issue(profile())] {
        assert_eq!(
            resolve(host.admit(&untrusted, AdmissionTarget::Inventory)),
            Err(IdentityError::NotAdmitted)
        );
    }
    assert_eq!(
        resolve(host.admit(&issuer.issue(who), AdmissionTarget::Profile)),
        Ok(Admission::Profile(profile()))
    );
}

#[test]
fn open_guest_has_no_profile_or_write_authority() {
    let (issuer, mut host) = host();
    let guest = issuer.issue(IngressEvidence::Guest);
    assert_eq!(
        resolve(host.admit(&guest, AdmissionTarget::Inventory)),
        Ok(Admission::Guest)
    );
    assert_eq!(
        resolve(host.admit(&guest, AdmissionTarget::Profile)),
        Err(IdentityError::NotAdmitted)
    );
    assert_eq!(
        resolve(host.admit(&guest, AdmissionTarget::FilamentClients)),
        Err(IdentityError::Forbidden)
    );
    assert_eq!(
        resolve(host.authorize(&guest, Action::MaintainInventory)),
        Err(IdentityError::Forbidden)
    );
    host.required = true;
    assert_eq!(
        resolve(host.admit(&guest, AdmissionTarget::Inventory)),
        Err(IdentityError::NotAdmitted)
    );
}

#[test]
fn permission_is_rechecked_and_outage_never_downgrades_to_guest() {
    let (issuer, mut host) = host();
    let original = issuer.issue(IngressEvidence::Session {
        profile: profile(),
        version: 1,
    });
    let action = Action::Personal { owner: profile() };
    assert_eq!(
        resolve(host.authorize(&original, action)),
        Ok(Admission::Profile(profile()))
    );
    let other = Action::Personal {
        owner: Uuid::from_u128(8).into(),
    };
    assert_eq!(
        resolve(host.authorize(&original, other)),
        Err(IdentityError::Forbidden)
    );
    host.available = false;
    assert_eq!(
        resolve(host.authorize(&original, action)),
        Err(IdentityError::Unavailable)
    );
    host.available = true;
    host.version = 2;
    assert_eq!(
        resolve(host.authorize(&original, action)),
        Err(IdentityError::NotAdmitted)
    );
}

#[test]
fn v1_public_decisions_are_exhaustive() {
    let host = host();
    let identity: &dyn Identity = &host.1;
    let operation = Action::Operate {
        machine: Uuid::from_u128(9).into(),
        job: JobControl::Observed,
    };
    let result = resolve(identity.authorize(&host.0.issue(IngressEvidence::Guest), operation));
    assert_eq!(VERSION, 1_u16);
    assert_eq!(result, Err(IdentityError::Forbidden));
    let Action::Operate { machine, job } = operation else {
        panic!("fixture changed")
    };
    let _: MachineId = machine;
    match job {
        JobControl::Observed | JobControl::Idle => {}
        JobControl::SubmittedBy(owner) => {
            let _: ProfileId = owner;
        }
    }
    match operation {
        Action::Assign { machine } | Action::Operate { machine, job: _ } => {
            let _: MachineId = machine;
        }
        Action::Personal { owner } | Action::ManageRequest { submitter: owner } => {
            let _: ProfileId = owner;
        }
        Action::ViewWorkshop
        | Action::ViewProduction
        | Action::MaintainInventory
        | Action::Submit
        | Action::Administer => {}
    }
    match result {
        Ok(Admission::Guest)
        | Err(IdentityError::NotAdmitted | IdentityError::Forbidden | IdentityError::Unavailable) =>
            {}
        Ok(Admission::Profile(id)) => {
            let _: ProfileId = id;
        }
    }
}
