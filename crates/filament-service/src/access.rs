//! Only the private proxy or the standalone sign-in gate sets these headers (ADR 0015).
//! Client credentials and Spoolman addresses never enter this route group.
use axum::extract::{FromRequestParts, MatchedPath, Request};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use prism3d_identity::ForwardedIdentity;
use prism3d_identity::cookie::Session;
use prism3d_identity::sign_in::permissions::{self, Action};
use sqlx::{PgPool, PgTransaction};

use crate::{AppState, Failure, Mode};

pub fn admin(headers: &HeaderMap) -> bool {
    matches!(
        ForwardedIdentity::from_headers(headers),
        Some(ForwardedIdentity::Admin(_))
    )
}

#[derive(Clone, Copy)]
pub struct Inventory {
    pub can_edit: bool,
}

/// Match the router's template, not a client-supplied prefix. Edit forms and
/// RFID discovery also use GET, but aren't part of monitoring.
fn monitoring(path: &str) -> bool {
    matches!(
        path,
        "/api/filament/catalog"
            | "/api/filament/catalog/filaments"
            | "/api/filament/catalog/filaments/{id}"
            | "/api/filament/catalog/colors/{id}"
            | "/api/filament/events"
            | "/api/filament/place-climate"
            | "/api/filament/printer-slot"
            | "/api/filament/places"
            | "/api/filament/places/{id}"
            | "/api/filament/spools"
            | "/api/filament/spools/{code}"
            | "/api/filament/spools/used-up"
            | "/api/filament/spools/on-order"
            | "/api/filament/reusable-spools"
            | "/api/filament/labels/colors/{file}"
            | "/api/filament/labels/places/{file}"
            | "/api/filament/labels/spools/{file}"
    )
}

pub async fn inventory(
    path: MatchedPath,
    mut request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    let identity =
        ForwardedIdentity::from_headers(request.headers()).ok_or(StatusCode::FORBIDDEN)?;
    let can_edit = matches!(
        identity,
        ForwardedIdentity::Member(_) | ForwardedIdentity::Admin(_)
    );
    if !can_edit
        && !(matches!(*request.method(), Method::GET | Method::HEAD) && monitoring(path.as_str()))
    {
        return Err(StatusCode::FORBIDDEN);
    }
    request.extensions_mut().insert(Inventory { can_edit });
    Ok(next.run(request).await)
}

pub async fn administration(request: Request, next: Next) -> Result<Response, StatusCode> {
    if !admin(request.headers()) {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(next.run(request).await)
}

/// Admission is not a write grant. Extract the proof before reading the body,
/// but take no connection until the handler has finished any external work.
pub struct Admin {
    pub pool: PgPool,
    session: Option<Session>,
}

impl FromRequestParts<AppState> for Admin {
    type Rejection = StatusCode;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, StatusCode> {
        let session = match state.mode {
            Mode::Bundled => None, // The private proxy and administration checked the headers.
            Mode::Standalone => Some(
                parts
                    .extensions
                    .remove::<Session>()
                    .ok_or(StatusCode::FORBIDDEN)?,
            ),
        };
        Ok(Self {
            pool: state.pool.clone(),
            session,
        })
    }
}

impl Admin {
    pub async fn begin(&self) -> Result<PgTransaction<'static>, Failure> {
        let mut tx = self.pool.begin().await?;
        if let Some(session) = &self.session
            && !permissions::hold(&mut tx, session, Action::Administer).await?
        {
            return Err(Failure::Forbidden);
        }
        Ok(tx)
    }

    /// Client management additionally needs required sign-in through commit.
    pub async fn begin_clients(&self) -> Result<PgTransaction<'static>, Failure> {
        let mut tx = self.begin().await?;
        if self.session.is_some() {
            let required: bool =
                sqlx::query_scalar("select required from sign_in_policy for share")
                    .fetch_one(&mut *tx)
                    .await?;
            if !required {
                return Err(Failure::Forbidden);
            }
        }
        Ok(tx)
    }
}
