//! An identity provider the deployment configured, and the URLs one may use.

use base64::Engine;
use sea_query::{Expr, ExprTrait, OnConflict, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

/// A provider from the deployment's providers file, checked when it was read.
#[derive(Debug, Clone)]
pub struct Provider {
    pub id: Uuid,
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
}

/// The configured provider with `id`, if the deployment still lists it.
pub fn configured(providers: &[Provider], id: Uuid) -> Option<&Provider> {
    providers.iter().find(|provider| provider.id == id)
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

/// A provider as the file describes it, before it is checked.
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
}

impl NewProvider {
    /// The provider, known by `id` from now on.
    pub fn with_id(self, id: Uuid) -> Provider {
        Provider {
            id,
            name: self.name.trim().to_string(),
            protocol: self.protocol,
            issuer_url: self.issuer_url,
            authorize_url: self.authorize_url,
            token_url: self.token_url,
            user_url: self.user_url,
            scope: self.scope,
            response_mode: self.response_mode,
            client_id: self.client_id,
            client_secret: self.client_secret,
        }
    }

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

pub async fn consume_login_state(pool: &PgPool, state: &str) -> Result<bool, sqlx::Error> {
    use sha2::Digest;
    let hash = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .encode(sha2::Sha256::digest(state.as_bytes()));
    let mut tx = pool.begin().await?;
    let (sql, args) = Query::delete()
        .from_table("login_attempts")
        .and_where(Expr::col("expires_at").lt(Expr::current_timestamp()))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    let (sql, args) = Query::insert()
        .into_table("login_attempts")
        .columns(["state_hash", "expires_at"])
        .values_panic([
            Expr::val(hash),
            Expr::cust("CURRENT_TIMESTAMP + interval '5 minutes'"),
        ])
        .on_conflict(OnConflict::new().do_nothing().to_owned())
        .build_sqlx(PostgresQueryBuilder);
    let inserted = sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(inserted.rows_affected() == 1)
}

#[cfg(test)]
#[path = "provider_tests.rs"]
mod tests;
