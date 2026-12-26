//! Bind a verified ingress user to this request's Storage administration only.

use std::{future::Future, pin::Pin, sync::OnceLock};

use axum::http::StatusCode;
use prism3d_contracts::host::identity_v1::{
    Action, Admission, AdmissionTarget, Caller, CallerAudience, Identity, IdentityError,
    bind_caller_audience,
};
use prism3d_identity::{ingress::VerifiedUser, sign_in::permissions};

use super::{Admin, Authority};

pub(super) fn admin(user: VerifiedUser) -> Admin {
    let (issuer, audience) = bind_caller_audience();
    Admin {
        caller: issuer.issue(user),
        authority: Authority::Ingress(Supervisor {
            audience,
            denial: OnceLock::new(),
        }),
    }
}

pub(super) struct Supervisor {
    audience: CallerAudience,
    // The Storage contract reports both authority and backend outages as
    // unavailable. Only an ingress failure must clear private browser drafts.
    denial: OnceLock<StatusCode>,
}

impl Supervisor {
    pub(super) fn denied(&self) -> Option<StatusCode> {
        self.denial.get().copied()
    }

    fn record_denial(&self, status: StatusCode) -> IdentityError {
        self.denial.get_or_init(|| status);
        match status {
            StatusCode::SERVICE_UNAVAILABLE => IdentityError::Unavailable,
            _ => IdentityError::Forbidden,
        }
    }
}

type Decision<'a> = Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>>;

impl Identity for Supervisor {
    fn admit<'a>(&'a self, caller: &'a Caller, target: AdmissionTarget) -> Decision<'a> {
        Box::pin(async move {
            if target != AdmissionTarget::Profile {
                return Err(IdentityError::Forbidden);
            }
            let user = self.audience.evidence::<VerifiedUser>(caller)?;
            user.authorize(permissions::Action::Administer)
                .await
                .map_err(|status| self.record_denial(status))?;
            Ok(Admission::Profile(user.profile().into()))
        })
    }

    fn authorize<'a>(&'a self, caller: &'a Caller, action: Action) -> Decision<'a> {
        if action == Action::Administer {
            self.admit(caller, AdmissionTarget::Profile)
        } else {
            Box::pin(std::future::ready(Err(IdentityError::Forbidden)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_ingress_adapter_does_not_grant_other_capabilities_or_accept_a_foreign_caller() {
        let (_, audience) = bind_caller_audience();
        let host = Supervisor {
            audience,
            denial: OnceLock::new(),
        };
        let caller = bind_caller_audience().0.issue(());
        assert_eq!(
            host.authorize(&caller, Action::Administer).await,
            Err(IdentityError::NotAdmitted)
        );
        assert_eq!(
            host.authorize(&caller, Action::Submit).await,
            Err(IdentityError::Forbidden)
        );
        assert_eq!(
            host.admit(&caller, AdmissionTarget::Inventory).await,
            Err(IdentityError::Forbidden)
        );
    }
}
