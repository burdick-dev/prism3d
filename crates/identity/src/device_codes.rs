//! Codes that add a passkey to a profile that already exists (ADR 0004): "Add a device" codes a
//! person makes for their own profile, and personal recovery codes. Only a hash
//! of each is kept, and a code is gone once used.

use chrono::{DateTime, Utc};
use sea_query::{Expr, ExprTrait, JoinType, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool, PgTransaction};
use uuid::Uuid;

use super::profiles::code_hash;
use super::profiles::new_code;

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
    change: &mut PgTransaction<'_>,
    kind: Kind,
    profile: Uuid,
) -> Result<Made, sqlx::Error> {
    let code = match kind {
        Kind::Device => new_code(),
        Kind::Recovery => {
            let (sql, args) = Query::delete()
                .from_table("join_codes")
                .and_where(Expr::col("kind").eq(Kind::Recovery.name()))
                .and_where(Expr::col("for_profile").eq(profile))
                .build_sqlx(PostgresQueryBuilder);
            sqlx::query_with(AssertSqlSafe(sql), args)
                .execute(&mut **change)
                .await?;
            format!("{}-{}", new_code(), new_code())
        }
    };
    let (sql, args) = Query::insert()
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
                Kind::Device => ten_minutes_from_now(),
                Kind::Recovery => Expr::cust("NULL"),
            },
            Expr::val(profile),
            Expr::val(profile),
        ])
        .returning_col("expires_at")
        .build_sqlx(PostgresQueryBuilder);
    let expires_at = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(&mut **change)
        .await?;
    Ok(Made { code, expires_at })
}

/// A code that is still good, with the profile it adds a passkey to.
pub struct Good {
    pub id: Uuid,
    pub profile: Uuid,
    pub name: String,
}

/// The device or recovery code `code` names, while it is still good, without using it up.
pub async fn good(pool: &PgPool, code: &str) -> Result<Option<Good>, sqlx::Error> {
    let (sql, args) = Query::select()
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
            Expr::col(("c", "kind")),
            Expr::col(("c", "expires_at")),
        ))
        .build_sqlx(PostgresQueryBuilder);
    let row: Option<(Uuid, Uuid, String)> = sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|(id, profile, name)| Good { id, profile, name }))
}

/// The host locks the active profile and enrolls the new key in this transaction.
/// Return the consumed purpose; an expired or already used code grants nothing.
pub async fn use_up(
    change: &mut PgTransaction<'_>,
    id: Uuid,
    profile: Uuid,
) -> Result<Option<Kind>, sqlx::Error> {
    let (sql, args) = Query::delete()
        .from_table("join_codes")
        .and_where(Expr::col("id").eq(id))
        .and_where(Expr::col("for_profile").eq(profile))
        .and_where(usable(Expr::col("kind"), Expr::col("expires_at")))
        .returning(Query::returning().expr(Expr::col("kind").eq(Kind::Recovery.name())))
        .build_sqlx(PostgresQueryBuilder);
    let recovery: Option<bool> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut **change)
        .await?;
    Ok(recovery.map(|recover| {
        if recover {
            Kind::Recovery
        } else {
            Kind::Device
        }
    }))
}

fn usable(kind: Expr, expires_at: Expr) -> Expr {
    kind.clone().eq(Kind::Recovery.name()).or(kind
        .eq(Kind::Device.name())
        .and(expires_at.gt(Expr::cust("clock_timestamp()"))))
}

pub(crate) fn ten_minutes_from_now() -> Expr {
    // Codes use wall time, not the potentially earlier start of the lock transaction.
    Expr::cust("clock_timestamp() + interval '10 minutes'")
}
