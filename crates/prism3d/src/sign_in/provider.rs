use base64::Engine;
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

impl Provider {
    /// Who vouches for an identity: the issuer an OIDC provider names, or the address an OAuth
    /// provider answers who someone is at. With the subject, it is what a profile is linked by.
    pub fn issuer(&self) -> &str {
        let issuer = match self.protocol.as_str() {
            "oidc" => self.issuer_url.as_deref(),
            _ => self.user_url.as_deref(),
        };
        issuer.unwrap_or_default().trim_end_matches('/')
    }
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
            "oidc" => self.validate_oidc(),
            "oauth2" => self.validate_oauth2(),
            _ => Err("protocol must be oidc or oauth2"),
        }
    }

    fn validate_oidc(&self) -> Result<(), &'static str> {
        let Some(issuer) = self.issuer_url.as_deref() else {
            return Err("an OIDC provider needs an issuer URL");
        };
        if !acceptable_url(issuer) {
            return Err("issuer URL must be https, or http on localhost");
        }
        Ok(())
    }

    fn validate_oauth2(&self) -> Result<(), &'static str> {
        let urls = [&self.authorize_url, &self.token_url, &self.user_url];
        if urls.iter().any(|url| url.is_none()) {
            return Err("an OAuth provider needs authorize, token, and user URLs");
        }
        if !urls
            .iter()
            .flat_map(|url| url.as_deref())
            .all(acceptable_url)
        {
            return Err("provider URLs must be https, or http on localhost");
        }
        Ok(())
    }
}

/// An https URL, or http only when the host is loopback. No userinfo, fragment, or backslash.
pub fn acceptable_url(value: &str) -> bool {
    let Some((https, rest)) = split_scheme(value) else {
        return false;
    };
    if rest.is_empty() || rest.contains(['#', ' ', '\\', '@']) {
        return false;
    }
    match host_of(rest) {
        Some(host) if !host.is_empty() => https || is_loopback(host),
        _ => false,
    }
}

/// Whether the URL is https, and what follows its scheme; `None` for any other scheme.
fn split_scheme(value: &str) -> Option<(bool, &str)> {
    if let Some(rest) = value.strip_prefix("https://") {
        return Some((true, rest));
    }
    value.strip_prefix("http://").map(|rest| (false, rest))
}

/// The host at the start of what follows the scheme: an IPv6 address in brackets, else up to the
/// port, path or query. `None` for a bracket that is never closed.
fn host_of(rest: &str) -> Option<&str> {
    if let Some(rest) = rest.strip_prefix('[') {
        return rest.find(']').map(|end| &rest[..end]);
    }
    rest.split([':', '/', '?']).next()
}

fn is_loopback(host: &str) -> bool {
    host == "localhost" || host == "127.0.0.1" || host == "::1"
}

/// A credential-free origin. Http is allowed only for loopback.
pub fn public_origin(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_end_matches('/');
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))?;
    if rest.is_empty() || rest.contains(['/', '?', '#', '\\', '@']) {
        return None;
    }
    // A port that is not a number, such as `https://workshop.example:bad`, is not an origin.
    if !acceptable_url(trimmed) || url::Url::parse(trimmed).is_err() {
        return None;
    }
    Some(trimmed.to_string())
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

pub async fn consume_login_state(pool: &PgPool, state: &str) -> Result<bool, sqlx::Error> {
    use sha2::Digest;
    let hash = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(sha2::Sha256::digest(state.as_bytes()));
    let mut tx = pool.begin().await?;
    sqlx::query("delete from login_attempts where expires_at < now()")
        .execute(&mut *tx)
        .await?;
    let inserted = sqlx::query(
        "insert into login_attempts (state_hash, expires_at)
         values ($1, now() + interval '5 minutes')
         on conflict do nothing",
    )
    .bind(hash)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(inserted.rows_affected() == 1)
}

pub async fn save_provider(
    pool: impl sqlx::PgExecutor<'_>,
    id: Uuid,
    provider: &NewProvider,
) -> Result<bool, sqlx::Error> {
    let result = sqlx::query(
        "update identity_providers
         set name = $2,
             protocol = $3,
             enabled = $4,
             issuer_url = $5,
             authorize_url = $6,
             token_url = $7,
             user_url = $8,
             scope = $9,
             response_mode = $10,
             client_id = $11,
             client_secret = $12
         where id = $1",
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
    .execute(pool)
    .await?;
    Ok(result.rows_affected() == 1)
}

#[cfg(test)]
#[path = "provider_tests.rs"]
mod tests;
