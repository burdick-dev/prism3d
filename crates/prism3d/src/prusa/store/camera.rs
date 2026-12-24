//! The cloud snapshot uses the enrolled binding, never a supplied provider
//! ID. The separate Buddy3D stream accepts only a private IPv4 address.

use std::net::Ipv4Addr;

use sea_query::{Asterisk, Expr, ExprTrait, Func, JoinType, LockType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::{Deserialize, Deserializer, Serialize};
use sqlx::AssertSqlSafe;
use url::Url;
use uuid::Uuid;

use super::{ACCOUNTS, Accounts, Action, BINDINGS, STALE, Saved, account_binding, organization_id};
use crate::error::{ApiError, ApiResult, internal};
use crate::prusa::discovery::printers::Key;

#[derive(PartialEq)]
pub(in crate::prusa) struct PhotoTarget {
    pub key: Key,
    pub hardware: Option<Vec<u8>>,
}

impl Accounts<'_> {
    /// Never start a provider request for a disabled or obsolete binding.
    pub async fn checkout_photo(
        &self,
        action: Action,
        check: Uuid,
        printer: Uuid,
    ) -> ApiResult<(Saved, PhotoTarget)> {
        let mut tx = self.write().await?;
        let saved = self.lease(&mut *tx, action, check).await?;
        let target = self.photo_target(&mut *tx, action, printer).await?;
        let (sql, args) = Query::select()
            .expr(Func::coalesce([
                Expr::col("poll_retry_at").gt(Expr::current_timestamp()),
                Expr::val(false),
            ]))
            .from(ACCOUNTS)
            .and_where(Expr::col("profile_id").eq(self.profile))
            .and_where(Expr::col("id").eq(action.id))
            .build_sqlx(PostgresQueryBuilder);
        let limited: bool = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
            .fetch_one(&mut *tx)
            .await
            .map_err(internal("check Prusa photo backoff"))?;
        if limited {
            return Err(ApiError::Status(axum::http::StatusCode::TOO_MANY_REQUESTS));
        }
        super::commit(tx).await?;
        Ok((saved, target))
    }

    pub async fn photo_target<'a>(
        &self,
        db: impl sqlx::Executor<'a, Database = sqlx::Postgres>,
        action: Action,
        printer: Uuid,
    ) -> ApiResult<PhotoTarget> {
        let (sql, args) = Query::select()
            .column("provider_id")
            .expr(organization_id(Expr::col("organization_id")))
            .column("hardware")
            .from(BINDINGS)
            .and_where(action.binding_scope(self.profile))
            .and_where(Expr::col("id").eq(printer))
            .and_where(Expr::col("cloud_snapshots"))
            .lock(LockType::Share)
            .build_sqlx(PostgresQueryBuilder);
        let (id, organization_id, hardware) = sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_optional(db)
            .await
            .map_err(internal("check Prusa photo binding"))?
            .ok_or(STALE)?;
        Ok(PhotoTarget {
            key: Key {
                id,
                organization_id,
            },
            hardware,
        })
    }
}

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
        let (sql, args) = Query::select()
            .column((ACCOUNTS, Asterisk))
            .columns([(BINDINGS, "buddy_camera_id"), (BINDINGS, "buddy_camera_ip")])
            .from(BINDINGS)
            .join(
                JoinType::InnerJoin,
                ACCOUNTS,
                account_binding(ACCOUNTS, BINDINGS),
            )
            .and_where(Expr::col((BINDINGS, "profile_id")).eq(self.profile))
            .and_where(Expr::col((BINDINGS, "id")).eq(printer))
            .and_where(Expr::col((BINDINGS, "buddy_camera_id")).eq(camera))
            .and_where(Expr::col((BINDINGS, "verified_revision")).equals((ACCOUNTS, "revision")))
            .and_where(Expr::col((ACCOUNTS, "sealed_grant")).is_not_null())
            .build_sqlx(PostgresQueryBuilder);
        let target = sqlx::query_as_with::<_, Target, _>(AssertSqlSafe(sql), args)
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
        let db = test_support::machines_database().await;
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
