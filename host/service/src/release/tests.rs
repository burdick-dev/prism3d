use super::{WorkshopProfile, workshop_document};
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode, header};
use tower::ServiceExt;

#[test]
fn the_normal_workshop_deployment_serves_the_full_release_document() {
    assert_eq!(
        WorkshopProfile::from_projects_profile(None).document(),
        "index.html"
    );
    assert_eq!(
        WorkshopProfile::from_projects_profile(Some("with_projects")).document(),
        "index.html"
    );
}

#[test]
fn the_reduced_project_deployment_selects_its_own_release_document() {
    assert_eq!(
        WorkshopProfile::from_projects_profile(Some("without_projects")).document(),
        "without-projects.html"
    );
}

#[tokio::test]
async fn a_packaged_projects_entry_is_not_served_if_the_project_app_is_absent() {
    let dist = tempfile::tempdir().expect("build directory");
    let projects = dist.path().join("projects");
    tokio::fs::create_dir(&projects)
        .await
        .expect("Projects build");
    let document = "<!doctype html><title>Projects fixture</title>";
    tokio::fs::write(projects.join("index.html"), document)
        .await
        .expect("Projects entry");
    for (profile, expected) in [
        (WorkshopProfile::Full, StatusCode::OK),
        (WorkshopProfile::WithoutProjects, StatusCode::NOT_FOUND),
    ] {
        let response = profile
            .pages::<()>(dist.path())
            .oneshot(request("/_prism3d/release/projects"))
            .await
            .expect("HTML response");
        assert_eq!(response.status(), expected);
        if expected == StatusCode::OK {
            assert_eq!(response.headers()["x-prism3d-document"], "host");
            assert_eq!(response.headers()[header::CONTENT_TYPE], "text/html");
            let html = to_bytes(response.into_body(), 512).await.unwrap();
            assert_eq!(html, document);
        }
    }
}

#[tokio::test]
async fn the_workshop_document_and_projects_route_follow_the_same_deployment_profile() {
    let dist = tempfile::tempdir().unwrap();
    let projects = dist.path().join("projects");
    tokio::fs::create_dir(&projects).await.unwrap();
    tokio::fs::write(
        projects.join("index.html"),
        "<title>Projects fixture</title>",
    )
    .await
    .unwrap();
    let projects = WorkshopProfile::configured()
        .pages::<()>(dist.path())
        .oneshot(request("/_prism3d/release/projects"))
        .await
        .unwrap();
    let selected_release = (workshop_document(), projects.status());
    assert!(
        [
            ("index.html", StatusCode::OK),
            ("without-projects.html", StatusCode::NOT_FOUND)
        ]
        .contains(&selected_release),
        "{selected_release:?}"
    );
}

fn request(path: &str) -> Request<Body> {
    Request::builder()
        .uri(path)
        .body(Body::empty())
        .expect("local request")
}
