use crate::support::{service, workshop_client};
use reqwest::{Client, Method};
use serde_json::json;

#[tokio::test]
async fn visitors_browse_but_only_members_change_inventory_and_only_admins_manage_settings() {
    let service = service().await;
    let guest = Client::new();
    let member = workshop_client("member");
    let stock = service.url("/api/filament/places");
    let body = json!({"kind":"shelf","name":"Studio"});
    for path in ["catalog", "spools", "places"] {
        assert_eq!(
            guest
                .get(service.url(&format!("/api/filament/{path}")))
                .send()
                .await
                .unwrap()
                .status(),
            200
        );
    }
    for attempt in [
        guest.post(&stock),
        guest.post(&stock).header("x-prism3d-role", "admin"),
        guest
            .post(&stock)
            .header("x-prism3d-profile", uuid::Uuid::new_v4().to_string()),
        guest
            .post(&stock)
            .header("x-prism3d-role", "member")
            .header("x-prism3d-role", "admin")
            .header("x-prism3d-profile", uuid::Uuid::new_v4().to_string()),
    ] {
        assert_eq!(attempt.json(&body).send().await.unwrap().status(), 403);
    }
    let count: i64 = sqlx::query_scalar("select count(*) from places where name='Studio'")
        .fetch_one(&service.pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    assert_eq!(
        member
            .post(&stock)
            .json(&body)
            .send()
            .await
            .unwrap()
            .status(),
        201
    );
    for (method, path) in [
        (Method::GET, "trusted-proxies"),
        (Method::GET, "tailscale"),
        (Method::GET, "clients"),
        (Method::POST, "spoolman/addresses"),
        (Method::PUT, "place-climate/ABC"),
    ] {
        for client in [&guest, &member] {
            let url = service.url(&format!("/api/filament/{path}"));
            assert_eq!(
                client
                    .request(method.clone(), url)
                    .send()
                    .await
                    .unwrap()
                    .status(),
                403
            );
        }
    }
}
