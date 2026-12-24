//! Exercise mounted routes with the real Host and two disposable stores.

use std::sync::Arc;

use axum::{Extension, Router};
use filament_service::{BundlePorts, ProxyIngress, Sources};
use prism3d_contracts::host::configuration_v1::bind_source_configuration;
use prism3d_host::{Host, HostSourceConfiguration, LocalIdentity, Product};
use prism3d_identity::{
    cookie::{Way, way_cookie},
    cookie_headers::SESSION_COOKIE,
};
use reqwest::{Client, StatusCode};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

use crate::support::{OwnerDatabase, settings};

const DOCUMENT: &str = "without-projects.html";
const API: &str = "/api/filament";
const SPOOLS: &str = "/spoolman/api/v1/spool";

async fn listen(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    format!("http://{address}")
}

struct Bundle {
    workshop: test_support::Postgres,
    inventory: OwnerDatabase,
    _web: tempfile::TempDir,
    host: Host,
    direct: String,
    proxy: String,
}

impl Bundle {
    async fn start() -> Self {
        let (workshop, inventory) =
            tokio::join!(test_support::host_database(), OwnerDatabase::fresh());
        inventory.pool.migrate().await.unwrap();
        let web = tempfile::tempdir().unwrap();
        tokio::fs::write(web.path().join(DOCUMENT), "<title>Reduced Filament</title>")
            .await
            .unwrap();
        let host = Host {
            product: Product::Prism3D,
            pool: workshop.pool.clone().into(),
            session_key: Arc::new([11; 32]),
            public_url: "https://workshop.example".into(),
            providers: Arc::default(),
            http: Client::new(),
            web_index: None,
        };
        let (grant, access) = bind_source_configuration();
        let mut settings = settings(&inventory, "/nonexistent/catalog".into());
        settings.public_url.clone_from(&host.public_url);
        settings.web_root = web.path().into();
        let (router, _changes) = filament_service::mount(
            &settings,
            inventory.pool.clone(),
            BundlePorts {
                host: host.clone(),
                identity: Arc::new(LocalIdentity::new(host.clone())),
                sources: Sources::from_release(
                    Arc::new(HostSourceConfiguration::new(host.pool.clone(), access)),
                    grant,
                ),
                machines: None,
                material_wakes: tokio::sync::watch::channel(()).1,
                document: DOCUMENT,
            },
        )
        .await
        .unwrap();
        let direct = listen(router.clone()).await;
        let proxy = listen(router.layer(Extension(ProxyIngress))).await;
        Self {
            workshop,
            inventory,
            _web: web,
            host,
            direct,
            proxy,
        }
    }
}

async fn admin(pool: &PgPool, host: &Host) -> (Uuid, String) {
    let (profile, passkey): (Uuid, Uuid) = sqlx::query_as(
        "with profile as (
            insert into profiles (id, name, workshop_role)
            values (gen_random_uuid(), 'Fixture Admin', 'admin') returning id
         )
         insert into passkeys(id, profile_id, credential_id, credential, label)
         select gen_random_uuid(), id, uuid_send(gen_random_uuid()), '{}', 'Fixture key' from profile
         returning profile_id, id",
    ).fetch_one(pool).await.unwrap();
    let proof = way_cookie(&host.session_key, Way::Passkey(passkey), profile, 0);
    (profile, format!("{SESSION_COOKIE}={proof}"))
}

#[tokio::test]
async fn mounted_inventory_uses_the_exact_host_session_and_release_document() {
    let bundle = Bundle::start().await;
    let (profile, cookie) = admin(&bundle.workshop.pool, &bundle.host).await;
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let catalog = format!("{}/filament/catalog?from=saved", bundle.proxy);
    let clients = format!("{}{API}/clients", bundle.proxy);
    let register = || {
        client
            .post(&clients)
            .header("cookie", &cookie)
            .json(&serde_json::json!({"name": "fixture", "scopes": ["spools:read"]}))
    };
    assert_eq!(
        register().send().await.unwrap().status(),
        StatusCode::FORBIDDEN
    );

    sqlx::query("update sign_in_policy set required = true")
        .execute(&bundle.workshop.pool)
        .await
        .unwrap();
    for (origin, status) in [
        (&bundle.direct, StatusCode::OK),
        (&bundle.proxy, StatusCode::UNAUTHORIZED),
    ] {
        let probe = client
            .get(format!("{origin}{API}/health"))
            .send()
            .await
            .unwrap();
        assert_eq!(probe.status(), status);
    }
    let unauthenticated = client.get(&catalog).send().await.unwrap();
    assert_eq!(unauthenticated.status(), StatusCode::FOUND);
    assert_eq!(
        unauthenticated.headers()["location"],
        "/login/return/filament/catalog?from=saved"
    );
    let admitted = client
        .get(&catalog)
        .header("cookie", &cookie)
        .send()
        .await
        .unwrap();
    assert_eq!(admitted.status(), StatusCode::OK);
    assert_eq!(admitted.headers()["x-prism3d-document"], "host");
    assert_eq!(
        admitted.text().await.unwrap(),
        "<title>Reduced Filament</title>"
    );
    let created = register().send().await.unwrap();
    assert_eq!(
        created.status(),
        StatusCode::CREATED,
        "{}",
        created.text().await.unwrap()
    );
    assert_eq!(
        client
            .get(&clients)
            .header("cookie", &cookie)
            .header("x-filament-if-profile", Uuid::new_v4().to_string())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN,
    );
    sqlx::query("delete from passkeys where profile_id = $1")
        .bind(profile)
        .execute(&bundle.workshop.pool)
        .await
        .unwrap();
    assert_eq!(
        register().send().await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_bundled_document_does_not_redirect_when_host_admission_is_unavailable() {
    let bundle = Bundle::start().await;
    sqlx::query("alter table sign_in_policy rename to unavailable_sign_in_policy")
        .execute(&bundle.workshop.pool)
        .await
        .unwrap();
    let response = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap()
        .get(format!("{}/filament/catalog", bundle.proxy))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!response.headers().contains_key("location"));
    assert!(!response.headers().contains_key("x-prism3d-document"));
}

#[tokio::test]
async fn the_direct_listener_cannot_assert_the_trusted_proxy_address() {
    let bundle = Bundle::start().await;
    let seed = match bundle.inventory.pool.engine() {
        filament_service::Engine::Postgres =>
            "insert into spoolman_addresses (id, network, name) values ($1, '192.0.2.4/32', 'fixture')",
        filament_service::Engine::Sqlite =>
            "insert into spoolman_addresses (id, network, name, network_family, network_first, network_last)
             values ($1, '192.0.2.4/32', 'fixture', 4, x'C0000204', x'C0000204')",
    };
    crate::owner_sql!(
        &bundle.inventory.pool,
        sqlx::query(seed).bind(Uuid::new_v4()),
        execute
    )
    .unwrap();
    let caller = Client::new();
    let request = |origin: &str| {
        caller
            .get(format!("{origin}{SPOOLS}"))
            .header("x-prism3d-client-address", "192.0.2.4")
            .header("x-prism3d-role", "admin")
    };
    assert_eq!(
        request(&bundle.direct).send().await.unwrap().status(),
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        request(&bundle.proxy).send().await.unwrap().status(),
        StatusCode::OK
    );
}
