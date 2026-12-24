use std::io::Write;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use prism3d_contracts::host::identity_v1::{
    Action, Admission, AdmissionTarget, Caller, CallerAudience, Identity, IdentityError, ProfileId,
    bind_caller_audience,
};
use prism3d_contracts::storage::objects_v1::{LocationId, StorageError};
use prism3d_storage::registry::{
    BucketCredentials, BucketCustody, LocalRegistry, ProtectedBucket, S3Deployment, S3Transport,
    Workspace,
};
use sqlx::sqlite::SqlitePoolOptions;
use uuid::Uuid;

use super::Backend;
use crate::library::ManagedStorage;
use crate::library::storage::BoundLocation;

struct Administrator(CallerAudience);

impl Identity for Administrator {
    fn admit<'a>(
        &'a self,
        _: &'a Caller,
        _: AdmissionTarget,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(async { Err(IdentityError::Forbidden) })
    }

    fn authorize<'a>(
        &'a self,
        caller: &'a Caller,
        action: Action,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Admission, IdentityError>> + Send + 'a>> {
        Box::pin(async move {
            assert_eq!(action, Action::Administer);
            Ok(Admission::Profile(*self.0.evidence(caller)?))
        })
    }
}

struct Disposable;

impl BucketCustody for Disposable {
    fn check(&self) -> Result<(), StorageError> {
        Ok(())
    }
}

type Marker = Arc<Mutex<Option<Bytes>>>;

async fn list_before_enrollment(request: Request, next: Next) -> Response {
    let uri = request.uri();
    if request.method() == Method::GET
        && uri.path() == "/projects/"
        && uri
            .query()
            .is_some_and(|q| q.split('&').any(|arg| arg == "max-keys=1"))
    {
        return "<ListBucketResult><KeyCount>0</KeyCount><IsTruncated>false</IsTruncated></ListBucketResult>"
            .into_response();
    }
    next.run(request).await
}

fn marker_route(marker: Marker) -> Router {
    let route = get(|State(marker): State<Marker>| async move {
        marker.lock().unwrap().clone().unwrap()
    })
    .put(
        |State(marker): State<Marker>, headers: axum::http::HeaderMap, bytes: Bytes| async move {
            let mut stored = marker.lock().unwrap();
            assert_eq!(headers[header::IF_NONE_MATCH], "*");
            assert!(stored.is_none());
            *stored = Some(bytes);
            StatusCode::OK
        },
    );
    Router::new()
        .route("/projects/.prism3d-storage-v1", route)
        .with_state(marker)
}

pub(super) async fn bucket(router: Router) -> Backend {
    let (registry, location) = enroll(router, Arc::default()).await;
    let storage = ManagedStorage::from_registry(Uuid::new_v4(), registry, location);
    // Workspace-only dispatch never accesses the Projects database.
    let unused = sqlx::PgPool::connect_lazy("postgres://unused:unused@127.0.0.1/unused").unwrap();
    Backend::Managed(BoundLocation::new(storage, location, unused.into()))
}

async fn enroll(router: Router, marker: Marker) -> (Arc<LocalRegistry>, LocationId) {
    let router = router
        .merge(marker_route(marker))
        .layer(middleware::from_fn(list_before_enrollment));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let bucket = ProtectedBucket::new(
        &address,
        "us-east-1",
        "projects",
        8 * 1024 * 1024,
        Arc::new(Disposable),
        S3Transport::TrustedPrivateHttp,
    )
    .unwrap();
    let deployment = S3Deployment::new([1; 32], [("fixture".into(), bucket)].into());
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    let registry = Arc::new(
        LocalRegistry::sqlite(pool, [].into())
            .await
            .unwrap()
            .with_s3(deployment),
    );
    let (issuer, audience) = bind_caller_audience();
    let admin = Administrator(audience);
    let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
    let credentials = BucketCredentials::new("fixture".into(), "fixture".into()).unwrap();
    let location = registry
        .admin(&admin)
        .enroll_bucket(&caller, "fixture", "Fixture", credentials)
        .await
        .unwrap();
    (registry, location.id)
}

#[tokio::test]
async fn workspace_transport_itself_refuses_keys_outside_a_project() {
    let (registry, location) = enroll(Router::new(), Arc::default()).await;
    let Workspace::Remote(workspace) = registry.projects_workspace().at(location).await.unwrap()
    else {
        panic!("enrolled remote location returned a local workspace");
    };
    for key in [
        ".prism3d-storage-v1",
        "objects/location/id",
        "Projects/project/../other/part.step",
        "Projects/project//part.step",
        "Projects/project/%2e%2e/part.step",
        "Projects/project/Project.JSON",
    ] {
        let file = tempfile::tempfile().unwrap();
        assert_eq!(
            workspace.put_file(key, file, 0).await,
            Err(StorageError::Conflict),
            "{key}"
        );
        assert_eq!(
            workspace.copy_file(key, 0, &mut tokio::io::sink()).await,
            Err(StorageError::Conflict),
            "{key}",
        );
    }
    assert_eq!(
        workspace
            .put_manifest("Projects/project.json", vec![], None)
            .await,
        Err(StorageError::Conflict),
    );
    assert_eq!(
        workspace.list("Projects/project/nested").await.err(),
        Some(StorageError::Conflict)
    );
}

#[tokio::test]
async fn an_acknowledged_put_with_a_changed_bucket_marker_is_not_confirmation() {
    let marker: Marker = Arc::default();
    let change_marker = marker.clone();
    let route = axum::routing::put(move |headers: axum::http::HeaderMap, bytes: Bytes| {
        let marker = change_marker.clone();
        async move {
            assert_eq!(headers[header::IF_NONE_MATCH], "*");
            assert_eq!(bytes, b"first".as_slice());
            *marker.lock().unwrap() = Some(Uuid::new_v4().to_string().into());
            StatusCode::OK
        }
    });
    let router = Router::new().route("/projects/Projects/{project}/part.step", route);
    let (registry, location) = enroll(router, marker).await;
    let workspace = registry.projects_workspace();
    let Workspace::Remote(remote) = workspace.at(location).await.unwrap() else {
        panic!("enrolled remote location returned a local workspace");
    };
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(b"first").unwrap();
    assert_eq!(
        remote.put_file("Projects/project/part.step", file, 5).await,
        Err(StorageError::Uncertain),
    );
    assert_eq!(
        workspace.at(location).await.err(),
        Some(StorageError::WrongRoot)
    );
}
