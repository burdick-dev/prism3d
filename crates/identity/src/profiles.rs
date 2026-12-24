//! People as local profiles (ADR 0004): a provider identity is linked to a profile by its issuer
//! and subject, and only a one-time code makes a new profile.

use sea_query::{
    Expr, ExprTrait, JoinType, LockType, Order, PostgresQueryBuilder, Query, SelectStatement,
};
use sea_query_sqlx::SqlxBinder;
use sha2::Digest;
use sqlx::{AssertSqlSafe, PgConnection, PgPool, PgTransaction};
use uuid::Uuid;

/// The spool codes' alphabet: capitals and digits without 0, O, 1, I and L.
const ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
const CODE_LENGTH: usize = 12;
pub const NAME_LIMIT: usize = 60;

/// A fresh code, such as `7KQM-2RX9-TB4H`.
pub fn new_code() -> String {
    let mut code = String::with_capacity(CODE_LENGTH + 2);
    let mut taken = 0;
    while taken < CODE_LENGTH {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).expect("operating system random");
        // 248 is the largest multiple of the alphabet's 31 letters below 256, so every letter is
        // as likely as another.
        for byte in bytes.into_iter().filter(|byte| *byte < 248) {
            if taken == CODE_LENGTH {
                break;
            }
            if taken > 0 && taken % 4 == 0 {
                code.push('-');
            }
            code.push(ALPHABET[usize::from(byte) % ALPHABET.len()] as char);
            taken += 1;
        }
    }
    code
}

/// What a code is stored as. Case, spaces and dashes do not matter.
pub fn code_hash(code: &str) -> String {
    let normal: String = code
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_uppercase())
        .collect();
    hex(&sha2::Sha256::digest(normal.as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A name a person chose for their profile, trimmed, or `None` when it is empty or too long.
pub fn profile_name(name: &str) -> Option<String> {
    let name = name.trim();
    let length = name.chars().count();
    (length > 0 && length <= NAME_LIMIT).then(|| name.to_string())
}

/// While no profile exists, replaces any setup code with a new one and returns it, to be printed
/// in the log. Once a profile exists, removes any setup code and returns `None`.
pub async fn setup_code(pool: &PgPool) -> Result<Option<String>, sqlx::Error> {
    let mut change = pool.begin().await?;
    lock_join_codes(&mut change).await?;
    let (sql, args) = Query::delete()
        .from_table("join_codes")
        .and_where(Expr::col("kind").eq("setup"))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *change)
        .await?;
    if any_profiles(&mut *change).await? {
        change.commit().await?;
        return Ok(None);
    }
    let code = new_code();
    let (sql, args) = Query::insert()
        .into_table("join_codes")
        .columns(["id", "code_hash", "kind"])
        .values_panic([
            Expr::val(Uuid::new_v4()),
            Expr::val(code_hash(&code)),
            Expr::val("setup"),
        ])
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *change)
        .await?;
    change.commit().await?;
    Ok(Some(code))
}

pub(crate) async fn lock_join_codes(db: &mut PgConnection) -> sqlx::Result<()> {
    // Serialize setup and recovery code replacements even when no code row exists.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query("lock table join_codes in share row exclusive mode")
        .execute(db)
        .await?;
    Ok(())
}

/// The id of a code that is still good, without using it up.
pub async fn good_code(pool: &PgPool, code: &str) -> Result<Option<Uuid>, sqlx::Error> {
    // Enrollment rechecks this decision when consuming the code.
    let (sql, args) = Query::select()
        .column("id")
        .from("workshop_joinable_codes")
        .and_where(Expr::col("code_hash").eq(code_hash(code)))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(pool)
        .await
}

/// True while no profile exists, so the next person in needs the setup code.
pub async fn nobody(pool: &PgPool) -> Result<bool, sqlx::Error> {
    Ok(!any_profiles(pool).await?)
}

pub(crate) async fn any_profiles(db: impl sqlx::PgExecutor<'_>) -> sqlx::Result<bool> {
    let (sql, args) = Query::select()
        .expr(Expr::exists(
            Query::select().expr(Expr::val(1)).from("profiles").take(),
        ))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_one(db)
        .await
}

pub(crate) fn locked_roster() -> SelectStatement {
    Query::select()
        .column("id")
        .from("profiles")
        .order_by("id", Order::Asc)
        .lock(LockType::Update)
        .take()
}

pub(crate) async fn revoke_codes(db: &mut PgConnection, profile: Uuid) -> sqlx::Result<()> {
    let (sql, args) = Query::delete()
        .from_table("join_codes")
        .and_where(
            Expr::col("for_profile")
                .eq(profile)
                .or(Expr::col("created_by").eq(profile)),
        )
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn linked_session(
    pool: &PgPool,
    profile: Uuid,
    issuer: &str,
    subject: &str,
) -> Result<(Uuid, i64), sqlx::Error> {
    let (sql, args) = Query::select()
        .columns([("s", "link_id"), ("p", "access_version")])
        .from_as("profiles", "p")
        .join_as(
            JoinType::InnerJoin,
            "profile_sign_ins",
            "s",
            Expr::col(("s", "profile_id")).eq(Expr::col(("p", "id"))),
        )
        .and_where(Expr::col(("p", "id")).eq(profile))
        .and_where(Expr::col(("p", "suspended")).not())
        .and_where(Expr::col(("s", "issuer")).eq(issuer))
        .and_where(Expr::col(("s", "subject")).eq(subject))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_as_with(AssertSqlSafe(sql), args)
        .fetch_one(pool)
        .await
}

/// A provider identity the sign-in host has already verified, with the code and
/// name it brought, if any. Never accept an issuer or subject from the browser.
pub struct Arrival<'a> {
    pub issuer: &'a str,
    pub subject: &'a str,
    pub provider_name: &'a str,
    pub code: Option<Uuid>,
    pub name: &'a str,
}

/// A profile lookup, not session authorization. For both `Linked` and `Joined`,
/// the host must call [`linked_session`] before issuing a cookie: even a suspended
/// profile can have a provider link.
#[derive(Debug, PartialEq, Eq)]
pub enum Admission {
    /// The identity is linked to this profile. A code it brought stays unused.
    Linked(Uuid),
    /// Its code made this profile, linked to the identity.
    Joined(Uuid),
    /// Not linked, and no code came with it.
    Unknown,
    /// Not linked, and its code has been used, has ended or was withdrawn.
    CodeGone,
}

/// Finds the profile an identity is linked to, or uses up the code it brought to make one. Two
/// arrivals of one identity take turns, so the second finds the first's link.
pub async fn admit(pool: &PgPool, arrival: &Arrival<'_>) -> Result<Admission, sqlx::Error> {
    let mut change = pool.begin().await?;
    lock_arrival(&mut change, arrival).await?;
    let (sql, args) = Query::select()
        .column("profile_id")
        .from("profile_sign_ins")
        .and_where(Expr::col("issuer").eq(arrival.issuer))
        .and_where(Expr::col("subject").eq(arrival.subject))
        .build_sqlx(PostgresQueryBuilder);
    let linked: Option<Uuid> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *change)
        .await?;
    if let Some(profile) = linked {
        super::bootstrap::confirm(&mut change, profile).await?;
        change.commit().await?;
        return Ok(Admission::Linked(profile));
    }
    let Some(code) = arrival.code else {
        return Ok(Admission::Unknown);
    };
    let profile = Uuid::new_v4();
    if !join(&mut change, code, profile, arrival.name).await? {
        return Ok(Admission::CodeGone);
    }
    let (sql, args) = Query::insert()
        .into_table("profile_sign_ins")
        .columns(["issuer", "subject", "profile_id", "provider_name"])
        .values_panic([
            Expr::val(arrival.issuer),
            Expr::val(arrival.subject),
            Expr::val(profile),
            Expr::val(arrival.provider_name),
        ])
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *change)
        .await?;
    change.commit().await?;
    Ok(Admission::Joined(profile))
}

async fn lock_arrival(db: &mut PgConnection, arrival: &Arrival<'_>) -> sqlx::Result<()> {
    // The Postgres transaction lock serializes concurrent arrivals before a link exists.
    let (sql, args) = Query::select()
        .expr(Expr::cust_with_exprs(
            "pg_advisory_xact_lock(hashtext($1 || ' ' || $2))",
            [Expr::val(arrival.issuer), Expr::val(arrival.subject)],
        ))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await?;
    Ok(())
}

/// Consume a valid code and create a profile. The host must save its first
/// verified credential in the same transaction. False if the code is gone.
pub async fn join(
    tx: &mut PgTransaction<'_>,
    code: Uuid,
    id: Uuid,
    name: &str,
) -> Result<bool, sqlx::Error> {
    let change = &mut **tx;
    lock_enrollment_roster(change).await?;
    let (sql, args) = Query::delete()
        .from_table("join_codes")
        .and_where(Expr::col("id").eq(code))
        .and_where(
            Expr::col("id").in_subquery(
                Query::select()
                    .column("id")
                    .from("workshop_joinable_codes")
                    .and_where(Expr::col("id").eq(code))
                    .take(),
            ),
        )
        .returning_col("kind")
        .build_sqlx(PostgresQueryBuilder);
    let kind: Option<String> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_optional(&mut *change)
        .await?;
    let Some(kind) = kind else {
        return Ok(false);
    };
    let admin = matches!(kind.as_str(), "setup" | "admin_recovery");
    let (sql, args) = Query::insert()
        .into_table("profiles")
        .columns(["id", "name", "workshop_role"])
        .values_panic([
            Expr::val(id),
            Expr::val(name),
            Expr::val(if admin { "admin" } else { "member" }),
        ])
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(&mut *change)
        .await?;
    if admin {
        let (sql, args) = Query::delete()
            .from_table("workshop_admin_bootstrap")
            .build_sqlx(PostgresQueryBuilder);
        sqlx::query_with(AssertSqlSafe(sql), args)
            .execute(change)
            .await?;
    }
    Ok(true)
}

async fn lock_enrollment_roster(db: &mut PgConnection) -> sqlx::Result<()> {
    // Take the PostgreSQL roster table lock before any code lock, just like nomination.
    // ast-grep-ignore: owner-handwritten-query
    sqlx::query("lock table profiles in row exclusive mode")
        .execute(db)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::code_hash;
    use super::new_code;
    use super::profile_name;

    #[test]
    fn a_code_is_three_groups_of_four_from_the_spool_alphabet_and_new_each_time() {
        let code = new_code();
        let groups: Vec<&str> = code.split('-').collect();
        assert_eq!(groups.len(), 3, "{code}");
        assert!(groups.iter().all(|group| group.len() == 4));
        assert!(
            code.chars()
                .all(|c| c == '-' || "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(c))
        );
        assert_ne!(new_code(), new_code());
    }

    #[test]
    fn a_code_is_matched_whatever_its_case_spaces_or_dashes() {
        assert_eq!(code_hash("7KQM-2RX9-TB4H"), code_hash(" 7kqm 2rx9tb4h "));
        assert_ne!(code_hash("7KQM-2RX9-TB4H"), code_hash("7KQM-2RX9-TB4J"));
    }

    #[test]
    fn a_name_is_trimmed_and_between_1_and_60_characters() {
        assert_eq!(profile_name("  Max "), Some("Max".to_string()));
        assert_eq!(profile_name("   "), None);
        assert_eq!(profile_name(&"é".repeat(60)), Some("é".repeat(60)));
        assert_eq!(profile_name(&"x".repeat(61)), None);
    }
}
