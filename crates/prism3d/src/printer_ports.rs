//! Only the release links the Machines and Host ports. Lock acquisition and
//! grant policy stay with the respective owners.

use std::{future::Future, pin::Pin, sync::Arc};

use axum::http::HeaderMap;
use printer_service::{
    PowerConnection, PowerProvider, PowerSource,
    permissions::{Access, Authority, Decision, GrantHold},
};
use prism3d_contracts::host::{
    configuration_v1::{SourceVersion, bind_source_configuration},
    identity_v1::{Action, Admission, AdmissionTarget, Caller, Identity, IdentityError, ProfileId},
};
use prism3d_home_assistant::{
    Connect, ProviderError, SavedConnection, Socket, load_manual_connection,
};
use prism3d_host::{LocalIdentity, source_configuration::PostgresSourceConfiguration};
use prism3d_identity::sign_in::permissions::Access as HostAccess;
use sqlx::PgPool;

struct PrinterIdentity(Arc<LocalIdentity>);

pub fn printer_authority(identity: Arc<LocalIdentity>) -> Arc<dyn Authority> {
    Arc::new(PrinterIdentity(identity))
}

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
        caller: &'a Caller,
        actions: &'a [Action],
    ) -> Decision<'a, Option<(Access, GrantHold)>> {
        Box::pin(async move {
            Ok(self
                .0
                .hold_actions(caller, actions)
                .await?
                .map(|(actor, transaction)| (access(actor), GrantHold::new(transaction))))
        })
    }

    fn recheck<'a>(
        &'a self,
        headers: &'a HeaderMap,
        action: Action,
    ) -> Decision<'a, Option<GrantHold>> {
        Box::pin(async move {
            Ok(self
                .0
                .hold_request(headers, action)
                .await?
                .map(GrantHold::new))
        })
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
    host: PgPool,
    http: reqwest::Client,
    identity: Arc<LocalIdentity>,
) -> printer_service::Ports {
    let (grant, access) = bind_source_configuration();
    printer_service::Ports {
        source_configuration: printer_service::SourceConfiguration::new(
            Arc::new(PostgresSourceConfiguration::new(host.clone(), access)),
            grant,
        ),
        power_provider: Arc::new(Provider(host)),
        pool,
        http,
        identity: printer_authority(identity),
    }
}

/// Bridge Host's saved provider to Machines without exporting credentials.
struct Provider(PgPool);

impl PowerProvider for Provider {
    fn load(&self) -> Decision<'_, Option<PowerSource>> {
        Box::pin(async {
            Ok(load_manual_connection(&self.0)
                .await?
                .map(|saved| PowerSource {
                    url: saved.credentials.url.clone(),
                    version: SourceVersion {
                        source: saved.source_id.into(),
                        revision: saved.revision.into(),
                    },
                    connection: Box::new(Connection {
                        host: self.0.clone(),
                        saved,
                    }),
                }))
        })
    }
}

struct Connection {
    host: PgPool,
    saved: SavedConnection,
}

impl PowerConnection for Connection {
    fn socket(&self) -> Pin<Box<dyn Future<Output = Result<Socket, ProviderError>> + Send + '_>> {
        Box::pin(self.saved.credentials.socket())
    }

    fn hold_credentials(&self) -> Decision<'_, Option<Box<dyn Send>>> {
        Box::pin(self.saved.hold_credentials(&self.host))
    }
}
