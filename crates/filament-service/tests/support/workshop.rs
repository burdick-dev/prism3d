//! Compose real owner ports on the workshop database, with a fixture-only identity issuer.

use std::{future::Future, pin::Pin, sync::Arc};

use axum::{
    Router,
    extract::Request,
    http::HeaderMap,
    middleware::{self, Next},
    response::Response,
};
use filament_service::{Settings, machines::Machines, place_climate::Sources};
use printer_service::{
    MaterialsPort, PlacementPort, UsageFeed,
    permissions::{Access, Authority, Decision},
};
use prism3d_contracts::{
    host::{
        configuration_v1::bind_source_configuration,
        identity_v1::{
            Action, Admission, AdmissionTarget, Caller, CallerAudience, CallerIssuer, Identity,
            IdentityError, ProfileId, bind_caller_audience,
        },
    },
    machines::{
        materials_v1::bind_filament_materials, readiness_v1::bind_filament_placement,
        usage_v1::bind_filament_usage,
    },
};
use prism3d_host::PostgresSourceConfiguration;
use prism3d_identity::ForwardedIdentity;
use sqlx::{PgConnection, PgPool};
use tokio::net::TcpListener;
use tokio::sync::watch;

pub(super) struct Workshop {
    database: test_support::Postgres,
    machines: Arc<Machines>,
    sources: Sources,
    issuer: Arc<CallerIssuer>,
    wakes: watch::Sender<()>,
}

impl Workshop {
    pub(super) fn new(database: test_support::Postgres) -> Self {
        let pool = &database.pool;
        let (issuer, audience) = bind_caller_audience();
        let (materials, materials_access) = bind_filament_materials();
        let (usage, usage_access) = bind_filament_usage();
        let (placement, placement_access) = bind_filament_placement();
        let machines = Machines::new(
            Arc::new(MaterialsPort::new(pool.clone(), materials_access)),
            materials,
            Arc::new(UsageFeed::new(pool.clone(), usage_access)),
            usage,
            Arc::new(PlacementPort::new(
                pool.clone(),
                Arc::new(FixtureAuthority(audience)),
                placement_access,
            )),
            placement,
        );
        let (configuration, configuration_access) = bind_source_configuration();
        let sources = Sources::from_release(
            Arc::new(PostgresSourceConfiguration::new(
                pool.clone(),
                configuration_access,
            )),
            configuration,
        );
        Self {
            database,
            machines: Arc::new(machines),
            sources,
            issuer: Arc::new(issuer),
            wakes: watch::channel(()).0,
        }
    }

    pub(super) fn pool(&self) -> &PgPool {
        &self.database.pool
    }

    pub(super) fn wake(&self) {
        self.wakes.send_replace(());
    }

    pub(super) async fn catch_up(&self, filament: &PgPool) {
        self.machines.catch_up(filament).await.expect("catch up");
    }

    pub(super) async fn start(&self, settings: &Settings) -> (TcpListener, Router) {
        let (listener, router) = filament_service::start_fixture_with_machines(
            settings,
            Some(self.machines.clone()),
            self.sources.clone(),
            self.wakes.subscribe(),
        )
        .await
        .expect("start split Filament fixture");
        let issuer = self.issuer.clone();
        let router = router.layer(middleware::from_fn(
            move |mut request: Request, next: Next| {
                let issuer = issuer.clone();
                async move {
                    if let Some(identity) = ForwardedIdentity::from_headers(request.headers()) {
                        request
                            .extensions_mut()
                            .insert(Arc::new(issuer.issue(identity)));
                    }
                    next.run(request).await
                }
            },
        ));
        (listener, router)
    }
}

struct FixtureAuthority(CallerAudience);

type Check<'a> = Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>>;

impl FixtureAuthority {
    fn access(&self, caller: &Caller) -> Result<Access, IdentityError> {
        Ok(match self.0.evidence::<ForwardedIdentity>(caller)? {
            ForwardedIdentity::Admin(profile) => Access::Admin {
                profile: *profile,
                version: 0,
            },
            ForwardedIdentity::Member(profile) => Access::Member {
                profile: *profile,
                version: 0,
                printer_ids: None,
            },
            ForwardedIdentity::Guest => Access::Guest,
        })
    }

    fn placement(&self, caller: &Caller, action: Action) -> Result<Access, IdentityError> {
        match (self.access(caller)?, action) {
            (
                access @ (Access::Admin { .. } | Access::Member { .. }),
                Action::MaintainInventory | Action::Assign { .. },
            ) => Ok(access),
            _ => Err(IdentityError::Forbidden),
        }
    }
}

fn profile(access: Access) -> Admission {
    match access {
        Access::Admin { profile, .. } | Access::Member { profile, .. } => {
            Admission::Profile(profile.into())
        }
        Access::Guest => Admission::Guest,
    }
}

impl Identity for FixtureAuthority {
    fn admit<'a>(&'a self, caller: &'a Caller, target: AdmissionTarget) -> Check<'a> {
        Box::pin(async move {
            if target != AdmissionTarget::Inventory {
                return Err(IdentityError::Forbidden);
            }
            self.access(caller).map(profile)
        })
    }

    fn authorize<'a>(&'a self, caller: &'a Caller, action: Action) -> Check<'a> {
        Box::pin(async move { self.placement(caller, action).map(profile) })
    }
}

impl Authority for FixtureAuthority {
    fn current<'a>(&'a self, _: &'a HeaderMap) -> Decision<'a, Option<Access>> {
        Box::pin(async { panic!("the placement port must not admit requests") })
    }

    fn session<'a>(&'a self, _: &'a HeaderMap) -> Decision<'a, Option<(Caller, ProfileId)>> {
        Box::pin(async { panic!("the placement port must not open sessions") })
    }

    fn hold<'a>(
        &'a self,
        _: &'a mut PgConnection,
        caller: &'a Caller,
        action: Action,
    ) -> Decision<'a, Option<Access>> {
        Box::pin(async move { Ok(self.placement(caller, action).ok()) })
    }

    fn recheck<'a>(
        &'a self,
        _: &'a HeaderMap,
        _: &'a mut PgConnection,
        _: Action,
    ) -> Decision<'a, bool> {
        Box::pin(async { panic!("the placement port must use admitted callers") })
    }
}
