//! Codes that add a passkey to a profile that already exists (ADR 0004): "Add a device" codes a
//! person makes for their own profile, and personal recovery codes. Only a hash
//! of each is kept, and a code is gone once used.

use chrono::{DateTime, Utc};
use prism3d_host_db::{Engine, Pool, Transaction, clock, query_pool, query_tx};
use sea_query::{Expr, ExprTrait, JoinType, Query};
use uuid::Uuid;

use super::profiles::code_hash;
use super::profiles::new_code;
use crate::database::sqlite_expiry;

/// What a code adds a passkey for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Another device of the person who made it. Ends after ten minutes.
    Device,
    /// A personal backup, valid until rotated, revoked or consumed.
    Recovery,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Device => "device",
            Kind::Recovery => "recovery",
        }
    }
}

/// A code just made. Shown once.
#[derive(serde::Serialize)]
pub struct Made {
    pub code: String,
    pub expires_at: Option<DateTime<Utc>>,
}

/// The host must verify the credential owner and hold their profile for update
/// on this transaction so replacement is atomic.
pub async fn make(
    change: &mut Transaction<'_>,
    kind: Kind,
    profile: Uuid,
) -> Result<Made, sqlx::Error> {
    let code = match kind {
        Kind::Device => new_code(),
        Kind::Recovery => {
            let delete = Query::delete()
                .from_table("join_codes")
                .and_where(Expr::col("kind").eq(Kind::Recovery.name()))
                .and_where(Expr::col("for_profile").eq(profile))
                .take();
            query_tx!(change, delete, query_with, execute)?;
            format!("{}-{}", new_code(), new_code())
        }
    };
    let insert = Query::insert()
        .into_table("join_codes")
        .columns([
            "id",
            "code_hash",
            "kind",
            "expires_at",
            "created_by",
            "for_profile",
        ])
        .values_panic([
            Expr::val(Uuid::new_v4()),
            Expr::val(code_hash(&code)),
            Expr::val(kind.name()),
            match kind {
                Kind::Device => ten_minutes_from_now(change.engine()),
                Kind::Recovery => Expr::cust("NULL"),
            },
            Expr::val(profile),
            Expr::val(profile),
        ])
        .returning_col("expires_at")
        .take();
    let expires_at = query_tx!(change, insert, query_scalar_with, fetch_one)?;
    Ok(Made { code, expires_at })
}

/// A code that is still good, with the profile it adds a passkey to.
pub struct Good {
    pub id: Uuid,
    pub profile: Uuid,
    pub name: String,
}

/// The device or recovery code `code` names, while it is still good, without using it up.
pub async fn good(pool: &Pool, code: &str) -> Result<Option<Good>, sqlx::Error> {
    let select = Query::select()
        .columns([("c", "id"), ("p", "id"), ("p", "name")])
        .from_as("join_codes", "c")
        .join_as(
            JoinType::InnerJoin,
            "profiles",
            "p",
            Expr::col(("p", "id")).eq(Expr::col(("c", "for_profile"))),
        )
        .and_where(Expr::col(("c", "code_hash")).eq(code_hash(code)))
        .and_where(Expr::col(("p", "suspended")).not())
        .and_where(usable(
            pool.engine(),
            Expr::col(("c", "kind")),
            Expr::col(("c", "expires_at")),
        ))
        .take();
    let row: Option<(Uuid, Uuid, String)> =
        query_pool!(pool, select, query_as_with, fetch_optional)?;
    Ok(row.map(|(id, profile, name)| Good { id, profile, name }))
}

/// The host locks the active profile and enrolls the new key in this transaction.
/// Return the consumed purpose; an expired or already used code grants nothing.
pub async fn use_up(
    change: &mut Transaction<'_>,
    id: Uuid,
    profile: Uuid,
) -> Result<Option<Kind>, sqlx::Error> {
    let delete = Query::delete()
        .from_table("join_codes")
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("for_profile").eq(profile))
        .and_where(usable(
            change.engine(),
            Expr::col("kind"),
            Expr::col("expires_at"),
        ))
        .returning(Query::returning().expr(Expr::col("kind").eq(Kind::Recovery.name())))
        .take();
    let recovery: Option<bool> = query_tx!(change, delete, query_scalar_with, fetch_optional)?;
    Ok(recovery.map(|recover| {
        if recover {
            Kind::Recovery
        } else {
            Kind::Device
        }
    }))
}

fn usable(engine: Engine, kind: Expr, expires_at: Expr) -> Expr {
    kind.clone().eq(Kind::Recovery.name()).or(kind
        .eq(Kind::Device.name())
        .and(expires_at.gt(clock(engine))))
}

pub(crate) fn ten_minutes_from_now(engine: Engine) -> Expr {
    // Codes use wall time, not the potentially earlier start of the lock transaction.
    match engine {
        Engine::Postgres => Expr::cust("clock_timestamp() + interval '10 minutes'"),
        Engine::Sqlite => sqlite_expiry(clock(engine), "+10 minutes"),
    }
}
