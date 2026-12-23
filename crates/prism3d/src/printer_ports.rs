//! Compatibility for the legacy workshop database. Only the release links
//! both sides of this boundary. Lock acquisition and grant policy stay in Host.

use std::{future::Future, pin::Pin, sync::Arc};

use axum::http::HeaderMap;
use printer_service::{
    PowerConnection, PowerProvider, PowerSource,
    permissions::{Access, Authority, Decision},
};
use prism3d_contracts::host::{
    configuration_v1::bind_source_configuration,
    identity_v1::{Action, Admission, AdmissionTarget, Caller, Identity, IdentityError, ProfileId},
};
use prism3d_home_assistant::{
    Connect, ProviderError, SavedConnection, Socket, load_manual_connection,
};
use prism3d_host::{LocalIdentity, source_configuration::PostgresSourceConfiguration};
use prism3d_identity::sign_in::permissions::Access as HostAccess;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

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
        power_provider: Arc::new(Provider(pool.clone())),
        pool,
        http,
        identity: printer_authority(identity),
    }
}

/// Only the release adapter sees the provider credential and both schemas.
/// Machines receives a connection and can drive the outlet it has verified.
struct Provider(PgPool);

impl PowerProvider for Provider {
    fn load(&self) -> Decision<'_, Option<PowerSource>> {
        Box::pin(async {
            Ok(load_manual_connection(&self.0)
                .await?
                .map(|saved| PowerSource {
                    url: saved.credentials.url.clone(),
                    connection: Box::new(Connection(saved)),
                }))
        })
    }
}

struct Connection(SavedConnection);

impl PowerConnection for Connection {
    fn socket(&self) -> Pin<Box<dyn Future<Output = Result<Socket, ProviderError>> + Send + '_>> {
        Box::pin(self.0.credentials.socket())
    }

    fn lock_binding<'a>(
        &'a self,
        tx: &'a mut PgConnection,
        printer: Uuid,
        revision: Uuid,
    ) -> Decision<'a, bool> {
        Box::pin(async move {
            // Match the authenticated credential, not a saved revision: an
            // identical credential save can refresh the revision.
            sqlx::query_scalar::<_, bool>(
                "select true
                 from printer_power_bindings b
                 join home_assistant_connection c on c.url = b.connection_url
                 where b.printer_id = $1 and b.revision = $2
                   and c.url = $3 and c.source_id = $4 and c.access_token = $5
                 for update of b for share of c",
            )
            .bind(printer)
            .bind(revision)
            .bind(&self.0.credentials.url)
            .bind(self.0.source_id)
            .bind(self.0.credentials.token())
            .fetch_optional(tx)
            .await
            .map(|found| found.is_some())
        })
    }
}
