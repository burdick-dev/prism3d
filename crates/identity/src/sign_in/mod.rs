//! Signing in with passkeys or configured identity providers, and the settings that control it.

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::Response;
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::AssertSqlSafe;
use tower_http::set_header::SetResponseHeaderLayer;

pub use crate::app::see_other;
use crate::{Host, cookie, device_codes, profiles};

mod devices;
mod flow;
mod jwks;
mod login;
mod passkey_codes;
mod passkey_store;
mod passkeys;
mod people;
pub mod permissions;
mod policy;
mod preset;
mod provider;
mod provider_file;
mod relying_party;
mod rules;
mod session;
mod settings_api;
mod token_fault;

pub use cookie::Session as AuthenticatedSession;
pub use cookie::code_challenge;
pub use cookie::random_token;
pub use cookie::session_cookie;
pub use jwks::{Jwks, decoding_key, select_key};
pub use profiles::setup_code;
pub use provider::Provider;
pub use provider::public_origin;
pub use provider_file::Secrets;
pub use provider_file::read_providers;
pub use provider_file::read_providers_file;
pub use session::admitted;
pub use session::{
    Target, admit_access, allow_public_api, authorize, checked_session, current_profile,
    current_session,
};
pub use token_fault::log_id_token_refusal;

/// Run once on the migrated local host, before serving. A provider removed
/// from the deployment must not revive old sessions if later restored. Keep
/// the issuer/subject mapping so the person can sign in again.
pub async fn prepare(
    pool: &sqlx::PgPool,
    providers: &[Provider],
) -> Result<Option<String>, sqlx::Error> {
    let (sql, args) = Query::update()
        .table("profile_sign_ins")
        .value("link_id", Expr::cust("gen_random_uuid()"))
        .and_where(configured_issuer(&people::issuers(providers)).not())
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(pool)
        .await?;
    setup_code(pool).await
}

fn configured_issuer(issuers: &[String]) -> Expr {
    // A bound PostgreSQL text array works even when no issuers are configured.
    Expr::cust_with_exprs(
        "($1 = ANY($2))",
        [Expr::col("issuer"), Expr::val(issuers.to_vec())],
    )
}

/// Only the local sign-in host mounts these routes. People and Settings also
/// check the actor's authority, regardless of whether admission is open.
pub fn routes(host: Host) -> Router {
    let protected = settings_api::routes()
        .merge(people::routes())
        .merge(devices::routes())
        .route_layer(middleware::from_fn_with_state(
            host.clone(),
            require_session,
        ));
    login::routes()
        .merge(passkeys::routes())
        .merge(session::routes())
        .merge(protected)
        .route_layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            header::HeaderValue::from_static("private, no-store"),
        ))
        .with_state(host)
}

async fn require_session(
    State(host): State<Host>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    if !admitted(&host, request.headers()).await? {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(next.run(request).await)
}
