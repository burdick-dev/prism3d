//! Only a bare private IPv4 address is configurable. Neither a browser nor
//! the stored value can select the scheme, credentials, port or stream path.

use std::net::Ipv4Addr;

use serde::{Deserialize, Deserializer, Serialize};
use url::Url;
use uuid::Uuid;

use super::{Accounts, Saved};
use crate::error::{ApiResult, internal};

fn address(input: &str) -> Option<Ipv4Addr> {
    input.parse::<Ipv4Addr>().ok().filter(Ipv4Addr::is_private)
}

/// Omitted keeps the target, explicit null forgets it.
pub(super) fn sent<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<Option<Option<Ipv4Addr>>, D::Error> {
    let ip = Option::<String>::deserialize(input)?;
    ip.map(|s| address(&s).ok_or_else(|| serde::de::Error::custom("Use a private IPv4 address.")))
        .transpose()
        .map(Some)
}

#[derive(sqlx::FromRow)]
pub(super) struct Stored {
    buddy_camera_id: Option<Uuid>,
    buddy_camera_ip: Option<String>,
}

#[derive(Serialize)]
pub(super) struct Camera {
    id: Uuid,
    kind: &'static str,
    shown: String,
}

impl Stored {
    fn url(&self) -> Option<Url> {
        let ip = address(self.buddy_camera_ip.as_deref()?)?;
        Url::parse(&format!("rtsp://{ip}/live")).ok()
    }

    pub(super) fn shown(&self) -> Option<Camera> {
        Some(Camera {
            id: self.buddy_camera_id?,
            kind: "rtsp",
            shown: self.url()?.to_string(),
        })
    }
}

#[derive(sqlx::FromRow)]
struct Target {
    #[sqlx(flatten)]
    account: Saved,
    #[sqlx(flatten)]
    camera: Stored,
}

impl Accounts<'_> {
    /// A media request rechecks only its own binding and sealed grant.
    /// Never refresh the grant or contact the provider on this path.
    pub async fn camera_target(&self, printer: Uuid, camera: Uuid) -> ApiResult<Option<Url>> {
        let target = sqlx::query_as::<_, Target>(
            "select a.*, p.buddy_camera_id, p.buddy_camera_ip from prusa_printers p
             join prusa_accounts a on a.profile_id = p.profile_id and a.id = p.account_id
             where p.profile_id = $1 and p.id = $2 and p.buddy_camera_id = $3
               and p.verified_revision = a.revision and a.sealed_grant is not null",
        )
        .bind(self.profile)
        .bind(printer)
        .bind(camera)
        .fetch_optional(self.pool)
        .await
        .map_err(internal("read personal Prusa camera"))?;
        Ok(target
            .filter(|t| self.connected(&t.account))
            .and_then(|t| t.camera.url()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SettingsKey;
    use crate::prusa::{Connector, Registration, Tokens};

    async fn saved_camera(access: &Accounts<'_>) -> (Uuid, Uuid, Uuid) {
        let account = Uuid::new_v4();
        let revision = Uuid::new_v4();
        let printer = Uuid::new_v4();
        let camera = Uuid::new_v4();
        let tokens = Tokens {
            access_token: "fixture".into(),
            refresh_token: Some("fixture".into()),
            expires: std::time::UNIX_EPOCH,
        };
        let subject = [1_u8; 32];
        let context = access.grant_context(account, revision, &subject);
        let sealed = access.seal(&context, tokens).unwrap();
        sqlx::query("insert into profiles (id,name,workshop_role) values ($1,'Ada','admin')")
            .bind(access.profile)
            .execute(access.pool)
            .await
            .unwrap();
        sqlx::query(
            "insert into prusa_accounts (profile_id,id,revision,name,subject_hash,sealed_grant)
             values ($1,$2,$3,'Lab',$4,$5)",
        )
        .bind(access.profile)
        .bind(account)
        .bind(revision)
        .bind(subject.as_slice())
        .bind(sealed)
        .execute(access.pool)
        .await
        .unwrap();
        sqlx::query(
            "insert into prusa_printers (profile_id,account_id,verified_revision,id,
             provider_id,organization_id,name,buddy_camera_id,buddy_camera_ip)
             values ($1,$2,$3,$4,'a','','Desk',$5,'10.1.2.3')",
        )
        .bind(access.profile)
        .bind(account)
        .bind(revision)
        .bind(printer)
        .bind(camera)
        .execute(access.pool)
        .await
        .unwrap();
        (printer, camera, revision)
    }

    // Stop at URL resolution: an authorized request must not dial the LAN in a test.
    #[tokio::test]
    async fn resolution_rechecks_the_verified_revision_and_opens_the_exact_grant() {
        let db = test_support::postgres().await;
        crate::migrate(&db.pool).await.unwrap();
        let access = Accounts {
            profile: Uuid::new_v4(),
            pool: &db.pool,
            key: &SettingsKey::from_hex(&"ab".repeat(32)).unwrap(),
            app: &Registration {
                transport: Connector::default().transport().unwrap(),
                client_id: "fixture".into(),
                redirect_uri: "https://workshop.example/callback".into(),
            },
        };
        let (printer, camera, revision) = saved_camera(&access).await;
        let resolve = || access.camera_target(printer, camera);
        assert_eq!(
            resolve().await.unwrap().unwrap().as_str(),
            "rtsp://10.1.2.3/live"
        );
        sqlx::query("update prusa_printers set verified_revision = gen_random_uuid()")
            .execute(&db.pool)
            .await
            .unwrap();
        assert!(resolve().await.unwrap().is_none());
        sqlx::query("update prusa_printers set verified_revision = $1")
            .bind(revision)
            .execute(&db.pool)
            .await
            .unwrap();
        sqlx::query("update prusa_accounts set sealed_grant = 'corrupt'")
            .execute(&db.pool)
            .await
            .unwrap();
        assert!(resolve().await.unwrap().is_none());
    }
}
