use super::*;
use prism3d_identity::cookie::{Way, way_cookie};
use reqwest::header;
use serde_json::{Value, json};
use uuid::Uuid;

const PROFILE: Uuid = Uuid::from_u128(22);

struct Release {
    child: Child,
    client: Client,
    url: String,
    session: String,
    host: sqlx::SqlitePool,
}

impl Release {
    async fn start(path: &Path, command: &mut Command) -> Self {
        let reserve = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = reserve.local_addr().unwrap();
        drop(reserve);
        let mut child = command
            .env("PRISM3D_BIND", addr.to_string())
            .env("RUST_LOG", "error")
            .spawn()
            .unwrap();
        let client = Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();
        wait_ready(&client, &mut child, &format!("http://{addr}/health")).await;
        let host = open_existing_sqlite(&path.join("host.sqlite3")).await;
        let passkey = Uuid::from_u128(23);
        sqlx::query("insert into profiles(id,name,workshop_role) values ($1,'Fixture','admin')")
            .bind(PROFILE)
            .execute(&host)
            .await
            .unwrap();
        sqlx::query(
            "insert into passkeys(id,profile_id,credential_id,credential,label)
             values ($1,$2,x'01','{}','Fixture')",
        )
        .bind(passkey)
        .bind(PROFILE)
        .execute(&host)
        .await
        .unwrap();
        let cookie = way_cookie(&[81; 32], Way::Passkey(passkey), PROFILE, 0);
        Self {
            child,
            client,
            url: format!("http://{addr}/api/storage/admin"),
            session: format!("prism3d_session={cookie}"),
            host,
        }
    }

    async fn overview(&self) -> Value {
        let response = self
            .client
            .get(&self.url)
            .header(header::COOKIE, &self.session)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let view: Value = response.json().await.unwrap();
        assert!(view.get("projects").is_none());
        view
    }

    async fn edit(&self, edit: Value, status: u16) {
        let response = self
            .client
            .put(&self.url)
            .header(header::COOKIE, &self.session)
            .json(&edit)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        if status == 409 {
            assert_eq!(
                response.json::<Value>().await.unwrap()["code"],
                "storage_conflict"
            );
        }
    }

    async fn denied(&self, signed_in: bool, status: u16) {
        for mut request in [self.client.get(&self.url), self.client.put(&self.url)] {
            if signed_in {
                request = request.header(header::COOKIE, &self.session);
            }
            let response = request
                .header("x-prism3d-role", "admin")
                .header("x-prism3d-profile", PROFILE.to_string())
                .send()
                .await
                .unwrap();
            assert_eq!(response.status(), status);
        }
    }

    async fn stop(mut self) {
        self.host.close().await;
        stop(&mut self.child).await;
    }
}

#[tokio::test]
async fn storage_is_never_provisioned_or_served_by_workshop_with_projects() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let mut command = standalone_machines_command(path);
    let unused = path.canonicalize().unwrap().join("unused");
    command
        .env("PRISM3D_STORAGE_DIR", &unused)
        .env("PROJECTS_PROFILE", "with_projects");
    let app = Release::start(path, &mut command).await;
    app.denied(true, 404).await;
    app.stop().await;
    assert!(!unused.exists());
    assert!(!path.join("prism3d-storage").exists());
}

#[tokio::test]
async fn storage_in_printers_rechecks_the_current_host_grant_without_enabling_clips() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    let mut command = standalone_machines_command(path);
    command.env("PROJECTS_PROFILE", "without_projects");
    let app = Release::start(path, &mut command).await;
    app.denied(false, 401).await;
    let view = app.overview().await;
    assert_eq!(view["roots"], json!([]));
    let local = &view["locations"][0];
    assert_eq!(local["kind"], "local");
    assert_eq!(local["health"], "available");
    assert_eq!(local["removable"], false);
    let reference = json!({"action":"remove", "id":local["id"], "revision":local["revision"]});
    app.edit(reference, 409).await;
    let edit =
        json!({"action":"quota", "id":local["id"], "revision":local["revision"], "bytes":"8192"});
    app.edit(edit, 204).await;
    let view = app.overview().await;
    assert_eq!(
        view["locations"][0]["capacity"]["admin_quota_bytes"],
        "8192"
    );
    sqlx::query("update profiles set workshop_role='member' where id=$1")
        .bind(PROFILE)
        .execute(&app.host)
        .await
        .unwrap();
    app.denied(true, 403).await;
    sqlx::query("delete from passkeys")
        .execute(&app.host)
        .await
        .unwrap();
    app.denied(true, 401).await;
    app.stop().await;
    assert!(path.join("prism3d-storage/local/.prism3d-storage").exists());
    assert!(!path.join("prism3d-storage/clips").exists());
}

#[tokio::test]
async fn storage_settings_uses_the_managed_clip_catalog_ceiling_and_archive_only() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().canonicalize().unwrap();
    let clips = clips::storage();
    let mut command = clips::managed(&path, clips.path());
    command
        .env("PRISM3D_CLIP_QUOTA_BYTES", "8192")
        .env("PRISM3D_CLIP_ARCHIVE_DIR", path.join("archive"))
        .env("PRISM3D_STORAGE_DIR", path.join("unused"));
    let app = Release::start(&path, &mut command).await;
    let view = app.overview().await;
    assert_eq!(view["roots"], json!(["archive"]));
    let initial = &view["locations"][0];
    assert_eq!(initial["capacity"]["deployment_limit_bytes"], "8192");
    let edit =
        json!({"action":"quota","id":initial["id"],"revision":initial["revision"],"bytes":"4096"});
    app.edit(edit, 204).await;
    app.stop().await;
    assert!(!path.join("prism3d-storage").exists());
    assert!(!path.join("unused").exists());
    assert!(!path.join("archive").exists());
    let catalog = open_existing_sqlite(&clips.path().join("catalog.sqlite3")).await;
    let saved: i64 = sqlx::query_scalar("select quota_bytes from storage_locations")
        .fetch_one(&catalog)
        .await
        .unwrap();
    assert_eq!(saved, 4096);
}
