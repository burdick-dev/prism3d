//! People as local profiles (ADR 0004): a provider identity is linked to a profile by its issuer
//! and subject, and only a one-time code makes a new profile.

use sha2::Digest;
use sqlx::PgConnection;
use sqlx::PgPool;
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
    sqlx::query("lock table join_codes in share row exclusive mode")
        .execute(&mut *change)
        .await?;
    sqlx::query("delete from join_codes where kind = 'setup'")
        .execute(&mut *change)
        .await?;
    let anyone: bool = sqlx::query_scalar("select exists (select 1 from profiles)")
        .fetch_one(&mut *change)
        .await?;
    if anyone {
        change.commit().await?;
        return Ok(None);
    }
    let code = new_code();
    sqlx::query("insert into join_codes (id, code_hash, kind) values ($1, $2, 'setup')")
        .bind(Uuid::new_v4())
        .bind(code_hash(&code))
        .execute(&mut *change)
        .await?;
    change.commit().await?;
    Ok(Some(code))
}

/// The id of a code that is still good, without using it up.
pub async fn good_code(pool: &PgPool, code: &str) -> Result<Option<Uuid>, sqlx::Error> {
    // A code that is still good: an invite before it ends, or the setup code while no profile
    // exists.
    sqlx::query_scalar(
        "select id from join_codes where code_hash = $1 and ((kind = 'invite' and expires_at > now()) \
         or (kind = 'setup' and not exists (select 1 from profiles)))",
    )
    .bind(code_hash(code))
    .fetch_optional(pool)
    .await
}

/// True while no profile exists, so the next person in needs the setup code.
pub async fn nobody(pool: &PgPool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("select not exists (select 1 from profiles)")
        .fetch_one(pool)
        .await
}

pub async fn profile_exists(pool: &PgPool, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("select exists (select 1 from profiles where id = $1)")
        .bind(id)
        .fetch_one(pool)
        .await
}

/// A provider identity that has just signed in, with the code and name it brought, if any.
pub struct Arrival<'a> {
    pub issuer: &'a str,
    pub subject: &'a str,
    pub provider_name: &'a str,
    pub code: Option<Uuid>,
    pub name: &'a str,
}

/// Whose profile an arrival signs in as.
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
    sqlx::query("select pg_advisory_xact_lock(hashtext($1 || ' ' || $2))")
        .bind(arrival.issuer)
        .bind(arrival.subject)
        .execute(&mut *change)
        .await?;
    let linked: Option<Uuid> = sqlx::query_scalar(
        "select profile_id from profile_sign_ins where issuer = $1 and subject = $2",
    )
    .bind(arrival.issuer)
    .bind(arrival.subject)
    .fetch_optional(&mut *change)
    .await?;
    if let Some(profile) = linked {
        return Ok(Admission::Linked(profile));
    }
    let Some(code) = arrival.code else {
        return Ok(Admission::Unknown);
    };
    let profile = Uuid::new_v4();
    if !join(&mut change, code, profile, arrival.name).await? {
        return Ok(Admission::CodeGone);
    }
    sqlx::query(
        "insert into profile_sign_ins (issuer, subject, profile_id, provider_name) \
         values ($1, $2, $3, $4)",
    )
    .bind(arrival.issuer)
    .bind(arrival.subject)
    .bind(profile)
    .bind(arrival.provider_name)
    .execute(&mut *change)
    .await?;
    change.commit().await?;
    Ok(Admission::Joined(profile))
}

/// Uses up `code`, if it is still good, to make profile `id` named `name`. False when the code has
/// been used, has ended or was withdrawn.
pub async fn join(
    change: &mut PgConnection,
    code: Uuid,
    id: Uuid,
    name: &str,
) -> Result<bool, sqlx::Error> {
    let used: Option<Uuid> = sqlx::query_scalar(
        "delete from join_codes where id = $1 and ((kind = 'invite' and expires_at > now()) \
         or (kind = 'setup' and not exists (select 1 from profiles))) returning id",
    )
    .bind(code)
    .fetch_optional(&mut *change)
    .await?;
    if used.is_none() {
        return Ok(false);
    }
    sqlx::query("insert into profiles (id, name) values ($1, $2)")
        .bind(id)
        .bind(name)
        .execute(&mut *change)
        .await?;
    Ok(true)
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
