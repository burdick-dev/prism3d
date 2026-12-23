use super::WorkshopProfile;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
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
async fn the_host_serves_the_filament_document_for_the_deployed_profile() {
    let dist = tempfile::tempdir().expect("build directory");
    let filament = dist.path().join("filament");
    std::fs::create_dir(&filament).expect("Filament build");
    std::fs::write(
        filament.join("index.html"),
        "Filament document in full release",
    )
    .expect("full release");
    std::fs::write(
        filament.join("without-projects.html"),
        "Filament document without Projects",
    )
    .expect("reduced release");
    for (profile, expected) in [
        (WorkshopProfile::Full, "Filament document in full release"),
        (
            WorkshopProfile::WithoutProjects,
            "Filament document without Projects",
        ),
    ] {
        let response = profile
            .pages::<()>(dist.path())
            .oneshot(request("/_prism3d/release/filament"))
            .await
            .expect("HTML response");
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["x-prism3d-document"], "host");
        assert_eq!(
            to_bytes(response.into_body(), 256).await.expect("document"),
            expected,
        );
    }
}

#[tokio::test]
async fn a_packaged_projects_entry_is_not_served_if_the_project_app_is_absent() {
    let dist = tempfile::tempdir().expect("build directory");
    let projects = dist.path().join("projects");
    std::fs::create_dir(&projects).expect("Projects build");
    std::fs::write(projects.join("index.html"), "Projects document").expect("Projects entry");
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
    }
}

fn request(path: &str) -> Request<Body> {
    Request::builder()
        .uri(path)
        .body(Body::empty())
        .expect("local request")
}
