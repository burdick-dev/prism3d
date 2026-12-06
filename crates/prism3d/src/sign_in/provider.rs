use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Provider {
    pub id: Uuid,
    pub name: String,
    pub protocol: String,
    pub enabled: bool,
    pub issuer_url: Option<String>,
    pub authorize_url: Option<String>,
    pub token_url: Option<String>,
    pub user_url: Option<String>,
    pub scope: Option<String>,
    pub response_mode: String,
    pub client_id: String,
    pub client_secret: String,
}

#[derive(Debug, Clone)]
pub struct NewProvider {
    pub name: String,
    pub protocol: String,
    pub issuer_url: Option<String>,
    pub authorize_url: Option<String>,
    pub token_url: Option<String>,
    pub user_url: Option<String>,
    pub scope: Option<String>,
    pub response_mode: String,
    pub client_id: String,
    pub client_secret: String,
    pub enabled: bool,
}

impl NewProvider {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.name.trim().is_empty() || self.client_id.is_empty() || self.client_secret.is_empty()
        {
            return Err("name, client id, and client secret are required");
        }
        if self.response_mode != "query" && self.response_mode != "form_post" {
            return Err("response mode must be query or form_post");
        }
        match self.protocol.as_str() {
            "oidc" => {
                let Some(issuer) = self.issuer_url.as_deref() else {
                    return Err("an OIDC provider needs an issuer URL");
                };
                if !is_http_url(issuer) {
                    return Err("issuer URL must be http or https");
                }
            }
            "oauth2" => {
                for url in [
                    self.authorize_url.as_deref(),
                    self.token_url.as_deref(),
                    self.user_url.as_deref(),
                ] {
                    let Some(url) = url else {
                        return Err("an OAuth provider needs authorize, token, and user URLs");
                    };
                    if !is_http_url(url) {
                        return Err("provider URLs must be http or https");
                    }
                }
            }
            _ => return Err("protocol must be oidc or oauth2"),
        }
        Ok(())
    }
}

fn is_http_url(value: &str) -> bool {
    let Some(rest) = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
    else {
        return false;
    };
    !rest.is_empty() && !value.contains(' ')
}

pub async fn insert_provider(pool: &PgPool, provider: &NewProvider) -> Result<Uuid, sqlx::Error> {
    let mut connection = pool.acquire().await?;
    insert_provider_on(&mut connection, provider).await
}

async fn insert_provider_on(
    connection: &mut sqlx::PgConnection,
    provider: &NewProvider,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into identity_providers
         (id, name, protocol, enabled, issuer_url, authorize_url, token_url, user_url, scope, response_mode, client_id, client_secret)
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)",
    )
    .bind(id)
    .bind(provider.name.trim())
    .bind(&provider.protocol)
    .bind(provider.enabled)
    .bind(&provider.issuer_url)
    .bind(&provider.authorize_url)
    .bind(&provider.token_url)
    .bind(&provider.user_url)
    .bind(&provider.scope)
    .bind(&provider.response_mode)
    .bind(&provider.client_id)
    .bind(&provider.client_secret)
    .execute(&mut *connection)
    .await?;
    Ok(id)
}

/// Inserts the deployment provider only when the table is empty.
///
/// The lock makes two processes starting together insert one row, not two.
pub async fn bootstrap_provider(
    pool: &PgPool,
    provider: &NewProvider,
) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("select pg_advisory_xact_lock(714013)")
        .execute(&mut *tx)
        .await?;
    let count: i64 = sqlx::query_scalar("select count(*) from identity_providers")
        .fetch_one(&mut *tx)
        .await?;
    if count > 0 {
        tx.commit().await?;
        return Ok(false);
    }
    insert_provider_on(&mut tx, provider).await?;
    tx.commit().await?;
    Ok(true)
}

pub async fn enabled_providers(pool: &PgPool) -> Result<Vec<Provider>, sqlx::Error> {
    sqlx::query_as(
        "select id, name, protocol, enabled, issuer_url, authorize_url, token_url, user_url, scope, response_mode, client_id, client_secret
         from identity_providers where enabled order by name",
    )
    .fetch_all(pool)
    .await
}

pub async fn all_providers(pool: &PgPool) -> Result<Vec<Provider>, sqlx::Error> {
    sqlx::query_as(
        "select id, name, protocol, enabled, issuer_url, authorize_url, token_url, user_url, scope, response_mode, client_id, client_secret
         from identity_providers order by name",
    )
    .fetch_all(pool)
    .await
}

pub async fn provider(pool: &PgPool, id: Uuid) -> Result<Option<Provider>, sqlx::Error> {
    sqlx::query_as(
        "select id, name, protocol, enabled, issuer_url, authorize_url, token_url, user_url, scope, response_mode, client_id, client_secret
         from identity_providers where id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

pub async fn update_provider(
    pool: &PgPool,
    id: Uuid,
    name: Option<&str>,
    enabled: Option<bool>,
    client_secret: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "update identity_providers
         set name = coalesce($2, name),
             enabled = coalesce($3, enabled),
             client_secret = coalesce($4, client_secret)
         where id = $1",
    )
    .bind(id)
    .bind(name.map(str::trim))
    .bind(enabled)
    .bind(client_secret)
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}
