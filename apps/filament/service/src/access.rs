//! Only the private proxy or the standalone sign-in gate sets these headers (ADR 0015).
//! Client credentials and Spoolman addresses never enter this route group.
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use axum::extract::{FromRequestParts, MatchedPath, Request};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use prism3d_contracts::host::identity_v1::Caller;
use prism3d_host::{HostPool, HostTransaction, LocalIdentity};
use prism3d_identity::ForwardedIdentity;
use prism3d_identity::cookie::Session;
use prism3d_identity::ingress::VerifiedUser;
use prism3d_identity::sign_in::permissions::Action;

use crate::database::{Pool, Transaction};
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
        "/api/filament/automatic-drying/{place}"
            | "/api/filament/catalog"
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
    pub pool: Pool,
    proof: Proof,
}

enum Proof {
    Bundled(Arc<LocalIdentity>, Arc<Caller>),
    PrivateFixture,
    Local(LocalAuthority, Session),
    Ingress(VerifiedUser),
}

/// The local Host pool used only for the sign-in write fence.
#[derive(Clone)]
pub(crate) struct LocalAuthority(pub(crate) HostPool);

impl FromRequestParts<AppState> for Admin {
    type Rejection = StatusCode;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, StatusCode> {
        let proof = match state.mode {
            Mode::Bundled => match &state.identity {
                Some(identity) => Proof::Bundled(
                    identity.clone(),
                    parts
                        .extensions
                        .get::<Arc<Caller>>()
                        .cloned()
                        .ok_or(StatusCode::FORBIDDEN)?,
                ),
                None => Proof::PrivateFixture,
            },
            Mode::HomeAssistant => Proof::Ingress(
                parts
                    .extensions
                    .remove::<VerifiedUser>()
                    .ok_or(StatusCode::FORBIDDEN)?,
            ),
            Mode::Standalone => Proof::Local(
                parts
                    .extensions
                    .get::<LocalAuthority>()
                    .cloned()
                    .ok_or(StatusCode::FORBIDDEN)?,
                parts
                    .extensions
                    .remove::<Session>()
                    .ok_or(StatusCode::FORBIDDEN)?,
            ),
        };
        Ok(Self {
            pool: state.pool.clone(),
            proof,
        })
    }
}

impl Admin {
    async fn confirm_ingress(&self) -> Result<(), Failure> {
        if let Proof::Ingress(user) = &self.proof {
            user.authorize(Action::Administer)
                .await
                .map_err(Failure::Ingress)?;
        }
        Ok(())
    }

    pub async fn begin(&self) -> Result<AdminTransaction, Failure> {
        self.fence().await?.begin().await
    }

    /// Acquire Host authority before checking a source and opening a Filament transaction.
    pub(crate) async fn fence(&self) -> Result<AdminFence<'_>, Failure> {
        self.acquire(false).await
    }

    async fn acquire(&self, require_sign_in: bool) -> Result<AdminFence<'_>, Failure> {
        let host_guard = match &self.proof {
            Proof::Bundled(identity, caller) => Some(
                identity
                    .hold_filament_administration(caller, require_sign_in)
                    .await?
                    .ok_or(Failure::Forbidden)?,
            ),
            Proof::Local(host, session) => Some(
                prism3d_host::hold_local_filament_administration(&host.0, session, require_sign_in)
                    .await?
                    .ok_or(Failure::Forbidden)?,
            ),
            Proof::PrivateFixture | Proof::Ingress(_) => None,
        };
        Ok(AdminFence {
            admin: self,
            host_guard,
        })
    }

    /// An insert or delete can also block after acquiring the connection.
    pub async fn commit(&self, tx: AdminTransaction) -> Result<(), Failure> {
        self.confirm_ingress().await?;
        tx.commit().await?;
        Ok(())
    }

    /// Client management additionally needs required sign-in through commit.
    pub async fn begin_clients(&self) -> Result<AdminTransaction, Failure> {
        self.acquire(true).await?.begin().await
    }
}

pub(crate) struct AdminFence<'a> {
    admin: &'a Admin,
    host_guard: Option<HostTransaction<'static>>,
}

impl AdminFence<'_> {
    /// A local Host transaction already fences SQLite writes. Validate a source
    /// within it rather than reserving another writer on the same database.
    pub(crate) fn host_transaction(&mut self) -> Option<&mut HostTransaction<'static>> {
        self.host_guard.as_mut()
    }

    pub(crate) async fn begin(self) -> Result<AdminTransaction, Failure> {
        let tx = self.admin.pool.begin().await?;
        self.admin.confirm_ingress().await?;
        Ok(AdminTransaction {
            tx,
            _host_guard: self.host_guard,
        })
    }
}

pub struct AdminTransaction {
    tx: Transaction<'static>,
    _host_guard: Option<HostTransaction<'static>>,
}

impl Deref for AdminTransaction {
    type Target = Transaction<'static>;

    fn deref(&self) -> &Self::Target {
        &self.tx
    }
}

impl DerefMut for AdminTransaction {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.tx
    }
}

impl AdminTransaction {
    pub async fn commit(self) -> sqlx::Result<()> {
        self.tx.commit().await
    }

    pub async fn rollback(self) -> sqlx::Result<()> {
        self.tx.rollback().await
    }
}
