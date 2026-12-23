//! Compatibility for the legacy workshop database. Only the release links
//! both sides of this boundary. Lock acquisition and grant policy stay in Host.

use std::{future::Future, pin::Pin, sync::Arc};

use axum::http::HeaderMap;
use printer_service::permissions::{Access, Authority, Decision};
use prism3d_contracts::host::{
    configuration_v1::bind_source_configuration,
    identity_v1::{Action, Admission, AdmissionTarget, Caller, Identity, IdentityError, ProfileId},
};
use prism3d_host::{LocalIdentity, source_configuration::PostgresSourceConfiguration};
use prism3d_identity::sign_in::permissions::Access as HostAccess;
use sqlx::{PgConnection, PgPool};

mod power;

struct PrinterIdentity(Arc<LocalIdentity>);

type Check<'a> = Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>>;

impl Identity for PrinterIdentity {
    fn admit<'a>(&'a self, caller: &'a Caller, target: AdmissionTarget) -> Check<'a> {
        self.0.admit(caller, target)
    }

    fn authorize<'a>(&'a self, caller: &'a Caller, action: Action) -> Check<'a> {
        self.0.authorize(caller, action)
    }
}

impl Authority for PrinterIdentity {
    fn current<'a>(&'a self, headers: &'a HeaderMap) -> Decision<'a, Option<Access>> {
        Box::pin(async { Ok(self.0.current(headers).await?.map(access)) })
    }

    fn session<'a>(&'a self, headers: &'a HeaderMap) -> Decision<'a, Option<(Caller, ProfileId)>> {
        Box::pin(self.0.verified_session(headers))
    }

    fn hold<'a>(
        &'a self,
        db: &'a mut PgConnection,
        caller: &'a Caller,
        action: Action,
    ) -> Decision<'a, Option<Access>> {
        Box::pin(async move { Ok(self.0.hold(db, caller, action).await?.map(access)) })
    }

    fn recheck<'a>(
        &'a self,
        headers: &'a HeaderMap,
        db: &'a mut PgConnection,
        action: Action,
    ) -> Decision<'a, bool> {
        Box::pin(self.0.recheck(headers, db, action))
    }
}

fn access(value: HostAccess) -> Access {
    match value {
        HostAccess::Guest => Access::Guest,
        HostAccess::Admin { profile, version } => Access::Admin { profile, version },
        HostAccess::Member {
            profile,
            version,
            printer_ids,
        } => Access::Member {
            profile,
            version,
            printer_ids,
        },
    }
}

pub fn printer_ports(
    pool: PgPool,
    http: reqwest::Client,
    identity: Arc<LocalIdentity>,
) -> printer_service::Ports {
    let (grant, access) = bind_source_configuration();
    printer_service::Ports {
        source_configuration: printer_service::SourceConfiguration::new(
            Arc::new(PostgresSourceConfiguration::new(pool.clone(), access)),
            grant,
        ),
        power_provider: Arc::new(power::Provider(pool.clone())),
        pool,
        http,
        identity: Arc::new(PrinterIdentity(identity)),
    }
}
