//! No Host, Production, Filament or Projects implementation is linked here.

use std::sync::atomic::{AtomicBool, Ordering};
use std::{future::Future, pin::Pin, sync::Arc, time::Duration};

use axum::{
    Json, Router,
    http::{HeaderMap, StatusCode},
    routing::get,
};
use prism3d_contracts::host::{
    configuration_v1::{
        SourceConfiguration as Configuration, SourceError, SourceGrant, SourceHold, SourceVersion,
        bind_source_configuration,
    },
    identity_v1::{
        Action, Admission, AdmissionTarget, Caller, Identity, IdentityError, ProfileId,
        bind_caller_audience,
    },
};
use serde_json::{Value, json};
use sqlx::PgConnection;
use tokio::net::TcpListener;
use uuid::Uuid;

use crate::permissions::{Access, Authority, Decision, SessionCaller};
use crate::{
    Cameras, Equipment, Ports, PowerProvider, PowerSource, Runtime, Sessions, SourceConfiguration,
};

#[derive(Default)]
pub(crate) struct IdentityFixture {
    pub(crate) denied: AtomicBool,
}

type Answer<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

impl Identity for IdentityFixture {
    fn admit<'a>(
        &'a self,
        _: &'a Caller,
        _: AdmissionTarget,
    ) -> Answer<'a, Result<Admission, IdentityError>> {
        Box::pin(async { Err(IdentityError::NotAdmitted) })
    }

    fn authorize<'a>(
        &'a self,
        _: &'a Caller,
        _: Action,
    ) -> Answer<'a, Result<Admission, IdentityError>> {
        Box::pin(async { Err(IdentityError::Forbidden) })
    }
}

impl Authority for IdentityFixture {
    fn current<'a>(&'a self, _: &'a HeaderMap) -> Decision<'a, Option<Access>> {
        Box::pin(async { Ok((!self.denied.load(Ordering::SeqCst)).then_some(Access::Guest)) })
    }

    fn session<'a>(&'a self, _: &'a HeaderMap) -> Decision<'a, Option<(Caller, ProfileId)>> {
        Box::pin(async { Ok(None) })
    }

    fn hold<'a>(
        &'a self,
        _: &'a mut PgConnection,
        _: &'a Caller,
        _: Action,
    ) -> Decision<'a, Option<Access>> {
        Box::pin(async {
            Ok(
                (!self.denied.load(Ordering::SeqCst)).then_some(Access::Admin {
                    profile: Uuid::nil(),
                    version: 0,
                }),
            )
        })
    }

    fn recheck<'a>(
        &'a self,
        _: &'a HeaderMap,
        _: &'a mut PgConnection,
        _: Action,
    ) -> Decision<'a, bool> {
        Box::pin(async { Ok(false) })
    }
}

impl IdentityFixture {
    pub(crate) fn caller(self: &Arc<Self>) -> SessionCaller {
        let (issuer, _) = bind_caller_audience();
        SessionCaller {
            authority: self.clone(),
            caller: issuer.issue(()),
            profile_id: Uuid::nil().into(),
        }
    }
}

struct NoSource;

impl Configuration for NoSource {
    fn current_source<'a>(
        &'a self,
        _: &'a SourceGrant,
    ) -> Answer<'a, Result<Option<SourceVersion>, SourceError>> {
        Box::pin(async { Ok(None) })
    }

    fn hold_source<'a>(
        &'a self,
        _: &'a SourceGrant,
        _: SourceVersion,
    ) -> Answer<'a, Result<SourceHold, SourceError>> {
        Box::pin(async { Err(SourceError::Changed) })
    }
}

impl PowerProvider for NoSource {
    fn load(&self) -> Decision<'_, Option<PowerSource>> {
        Box::pin(async { Ok(None) })
    }
}

async fn listener(router: Router) -> (String, tokio::task::JoinHandle<()>) {
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = socket.local_addr().unwrap();
    let task = tokio::spawn(async move { axum::serve(socket, router).await.unwrap() });
    (format!("http://{addr}"), task)
}

#[tokio::test]
async fn printer_starts_polls_saved_equipment_and_serves_without_any_other_service() {
    let fixture = test_support::migrated_by_prism3d().await;
    // Remove the Host admission table; a hidden dependency cannot admit by
    // accidentally querying the legacy shared schema.
    sqlx::query("alter table profiles rename to unopened_profiles")
        .execute(&fixture.pool)
        .await
        .unwrap();
    let peer = Router::new().route("/printer/objects/query", get(|| async {
        Json(json!({"result":{"status":{"print_stats":{"state":"printing","filename":"fixture.gcode"}}}}))
    }));
    let (peer_url, peer) = listener(peer).await;
    let id = Uuid::new_v4();
    sqlx::query("insert into printers (id,name,protocol,address,status) values ($1,'Fixture','moonraker',$2,'unavailable')")
        .bind(id).bind(peer_url).execute(&fixture.pool).await.unwrap();
    let identity = Arc::new(IdentityFixture::default());
    let (grant, _) = bind_source_configuration();
    let runtime = Runtime::initialize(
        Ports {
            pool: fixture.pool.clone(),
            identity: identity.clone(),
            source_configuration: SourceConfiguration::new(Arc::new(NoSource), grant),
            power_provider: Arc::new(NoSource),
            http: reqwest::Client::new(),
        },
        Equipment {
            sessions: Sessions::new(Duration::from_millis(50)),
            cameras: Cameras::new(Duration::from_secs(10)),
            filaments: Arc::default(),
        },
    )
    .await
    .unwrap();
    let mut material_wakes = runtime.sessions().material_wakes();
    runtime.resume().await.unwrap();
    tokio::time::timeout(Duration::from_secs(10), material_wakes.changed())
        .await
        .expect("committed equipment status wakes material readers")
        .unwrap();
    use prism3d_contracts::machines::materials_v1::{
        ActivePrint, MaterialsReader, bind_filament_materials,
    };
    let (grant, access) = bind_filament_materials();
    let owner = crate::MaterialsPort::new(fixture.pool.clone(), access);
    assert_eq!(
        owner.current(&grant).await.unwrap()[0].active_print,
        Some(ActivePrint::Printing)
    );
    let (service, server) = listener(runtime.routes()).await;
    let fleet = format!("{service}/api/printers");
    let printer = tokio::time::timeout(Duration::from_secs(10), printing(&fleet))
        .await
        .expect("saved printer reached loopback status");
    assert_eq!(printer["status"], "connected");
    assert_eq!(printer["id"], id.to_string());
    assert_eq!(
        reqwest::get(format!("{service}/api/session/check"))
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    identity.denied.store(true, Ordering::SeqCst);
    assert_eq!(
        reqwest::get(&fleet).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    runtime.sessions().stop(id);
    server.abort();
    peer.abort();
}

async fn printing(fleet: &str) -> Value {
    loop {
        let printers: Vec<Value> = reqwest::get(fleet)
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(printers.len(), 1);
        let printer = printers.into_iter().next().unwrap();
        if printer["job_state"] == "printing" {
            return printer;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
