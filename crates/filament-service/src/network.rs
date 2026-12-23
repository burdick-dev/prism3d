//! Addresses as the Spoolman-compatible API's allowlist and the trusted proxies read them (ADR 0014,
//! ADR 0025): an entry, which is one address or a CIDR range, and an address a proxy reports.

use std::net::IpAddr;

use axum::Json;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use serde::Serialize;
use sqlx::PgPool;
use sqlx::postgres::PgRow;
use uuid::Uuid;

use crate::Failure;
use crate::access::Admin;

/// An entry as settings shows it: one address bare, a range with its prefix. For a `cidr` column
/// named `network`.
pub const SHOWN: &str = "case when masklen(network) = case family(network) when 4 then 32 \
                         else 128 end then host(network) else network::text end";

/// The longest name an entry may have.
const NAME_LIMIT: usize = 80;

/// An entry and its name, trimmed, as a settings list takes them, or what is wrong with them.
pub fn checked(network: &str, name: &str) -> Result<(String, String), Failure> {
    let network = entry(network).map_err(|wrong| Failure::Refused(wrong.message()))?;
    let name = name.trim();
    if name.is_empty() {
        return Err(Failure::Refused("Say what is at this address.".into()));
    }
    if name.chars().count() > NAME_LIMIT {
        return Err(Failure::Refused(format!(
            "A name is at most {NAME_LIMIT} characters."
        )));
    }
    Ok((network, name.to_string()))
}

/// An entry of a settings list that overlaps another one, and whether it holds all of it, named
/// for a refusal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct Overlap {
    pub name: String,
    #[serde(rename = "network")]
    pub shown: String,
    pub covers: bool,
    #[serde(rename = "requested_network")]
    pub ours: String,
}

/// Which settings list contains the entry that blocked a write.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OverlapCode {
    TrustedProxyOverlap,
    SpoolmanAddressOverlap,
}

/// What kept an entry out, as the list is when the refusal is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InTheWay {
    /// The entry in the way was removed since.
    Gone,
    /// The entry in the way holds all of ours.
    Covers(Overlap),
    /// Ours would hold the entry in the way, or part of it.
    Inside(Overlap),
}

impl InTheWay {
    /// Keep the conflict code even when the blocking entry has since disappeared.
    pub fn conflict(self, code: OverlapCode, describe: impl FnOnce(&Self) -> String) -> Failure {
        let message = describe(&self);
        let overlap = match self {
            Self::Gone => None,
            Self::Covers(overlap) | Self::Inside(overlap) => Some(overlap),
        };
        Failure::NetworkOverlap {
            code,
            overlap,
            message,
        }
    }
}

impl From<Option<Overlap>> for InTheWay {
    fn from(found: Option<Overlap>) -> Self {
        match found {
            None => Self::Gone,
            Some(overlap) if overlap.covers => Self::Covers(overlap),
            Some(overlap) => Self::Inside(overlap),
        }
    }
}

/// The oldest entry of `table`, a list with `name` and `network` columns, that overlaps any of
/// `networks`, with the first of them it overlaps as `ours`.
pub async fn overlap(
    pool: &PgPool,
    table: &'static str,
    networks: &[&str],
) -> Result<Option<Overlap>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select name, {SHOWN} as shown, network >>= network(ours.address::inet) as covers, \
         (select {SHOWN} from (select network(ours.address::inet) as network) shown) as ours \
         from {table}, unnest($1::text[]) with ordinality as ours(address, place) \
         where network && network(ours.address::inet) order by ours.place, created_at limit 1"
    )))
    .bind(networks)
    .fetch_optional(pool)
    .await
}

/// The constraint that refused a write, if one did.
pub fn refused_by(error: &sqlx::Error) -> Option<&str> {
    error
        .as_database_error()
        .and_then(|error| error.constraint())
}

/// What to say when `constraint` refuses an entry: the entry in the way is looked up in `table`.
pub struct Refusal {
    pub constraint: &'static str,
    pub table: &'static str,
    pub says: fn(InTheWay) -> Failure,
}

/// Adds an entry to `table` (a settings list with `id`, `network`, `name`, `created_at` and the
/// `last` column) and answers 201 with it, or the refusal of the constraint that kept it out.
pub async fn add<T>(
    admin: Admin,
    table: &'static str,
    last: &'static str,
    (network, name): (String, String),
    refusals: &[Refusal],
) -> Result<Response, Failure>
where
    T: for<'r> sqlx::FromRow<'r, PgRow> + Serialize + Send + Unpin,
{
    let mut tx = admin.begin().await?;
    let added: Result<T, sqlx::Error> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "insert into {table} (id, network, name) values ($1, network($2::inet), $3) \
         returning id, {SHOWN} as network, name, created_at, {last}"
    )))
    .bind(Uuid::new_v4())
    .bind(&network)
    .bind(&name)
    .fetch_one(&mut *tx)
    .await;
    match added {
        Ok(entry) => {
            admin.commit(tx).await?;
            Ok((StatusCode::CREATED, Json(entry)).into_response())
        }
        Err(error) => {
            tx.rollback().await?;
            Err(refused(&admin.pool, error, refusals, &[&network]).await)
        }
    }
}

/// What to answer for `error`, from adding `networks`: the refusal of the constraint that kept
/// them out, naming the entry in the way, or the error itself.
pub async fn refused(
    pool: &PgPool,
    error: sqlx::Error,
    refusals: &[Refusal],
    networks: &[&str],
) -> Failure {
    let refusal = refused_by(&error).and_then(|constraint| {
        refusals
            .iter()
            .find(|refusal| refusal.constraint == constraint)
    });
    let Some(refusal) = refusal else {
        return error.into();
    };
    match overlap(pool, refusal.table, networks).await {
        Ok(found) => (refusal.says)(found.into()),
        Err(error) => error.into(),
    }
}

/// An entry read back from Postgres, `address/prefix`, to tell whether it covers an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Network {
    address: IpAddr,
    prefix: u8,
}

impl Network {
    /// An entry as Postgres writes a `cidr`, or `None` when it is not one.
    pub fn parse(text: &str) -> Option<Self> {
        let (address, prefix) = text.split_once('/')?;
        let address = address.parse::<IpAddr>().ok()?;
        let prefix = prefix.parse::<u8>().ok()?;
        let most = if address.is_ipv4() { 32 } else { 128 };
        (prefix <= most).then_some(Self { address, prefix })
    }

    /// Whether `address` is inside this entry. An address of the other family never is.
    pub fn covers(&self, address: IpAddr) -> bool {
        let keep = |bits: u32, width: u32| -> u128 {
            if bits == 0 {
                0
            } else {
                (!0u128 << (width - bits)) & (!0u128 >> (128 - width))
            }
        };
        match (self.address, address.to_canonical()) {
            (IpAddr::V4(ours), IpAddr::V4(theirs)) => {
                let mask = keep(u32::from(self.prefix), 32);
                u128::from(u32::from(ours)) & mask == u128::from(u32::from(theirs)) & mask
            }
            (IpAddr::V6(ours), IpAddr::V6(theirs)) => {
                let mask = keep(u32::from(self.prefix), 128);
                u128::from(ours) & mask == u128::from(theirs) & mask
            }
            _ => false,
        }
    }
}

/// Why what was typed is not an entry.
#[derive(Debug, PartialEq, Eq)]
pub enum NotAnEntry {
    /// Nothing was typed.
    Missing,
    /// What was typed, which is neither an address nor a range.
    Wrong(String),
}

impl NotAnEntry {
    /// What to tell the person who typed it.
    pub fn message(&self) -> String {
        match self {
            Self::Missing => "Give the address.".into(),
            Self::Wrong(text) => format!(
                "{text} is not an address. Write one such as 192.168.1.42, or a range such as \
                 192.168.1.40/29."
            ),
        }
    }
}

/// An entry as Postgres reads it into a `cidr`, once `network()` clears its host bits: one address
/// is a range of one. An IPv4 address written as IPv6 is read as IPv4.
pub fn entry(text: &str) -> Result<String, NotAnEntry> {
    let text = text.trim();
    if text.is_empty() {
        return Err(NotAnEntry::Missing);
    }
    let wrong = || NotAnEntry::Wrong(text.to_string());
    let (address, prefix) = match text.split_once('/') {
        Some((address, prefix)) => (address, Some(prefix)),
        None => (text, None),
    };
    let written = address
        .trim()
        .parse::<IpAddr>()
        .map_err(|_not_an_address| wrong())?;
    let most = if written.is_ipv4() { 32 } else { 128 };
    let prefix = match prefix {
        None => most,
        Some(prefix) => prefix
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|prefix| *prefix <= most)
            .ok_or_else(wrong)?,
    };
    let address = written.to_canonical();
    // An IPv4 address written as IPv6 keeps its last 32 bits; its prefix counts only those.
    let prefix = if address == written {
        prefix
    } else {
        prefix.checked_sub(96).ok_or_else(wrong)?
    };
    Ok(format!("{address}/{prefix}"))
}

/// An address a proxy reports, or `None` when it is not one. An IPv4 address written as IPv6 is
/// read as IPv4.
pub fn address(header: &str) -> Option<IpAddr> {
    header
        .trim()
        .parse::<IpAddr>()
        .ok()
        .map(|address| address.to_canonical())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_a_range_of_one() {
        assert_eq!(entry(" 192.168.1.42 ").unwrap(), "192.168.1.42/32");
        assert_eq!(entry("fd00::42").unwrap(), "fd00::42/128");
    }

    #[test]
    fn a_range_keeps_its_prefix() {
        assert_eq!(entry("192.168.1.40/29").unwrap(), "192.168.1.40/29");
        assert_eq!(entry("fd00::/64").unwrap(), "fd00::/64");
        assert_eq!(entry("10.0.0.0/0").unwrap(), "10.0.0.0/0");
    }

    #[test]
    fn an_ipv4_address_written_as_ipv6_is_ipv4() {
        assert_eq!(entry("::ffff:192.168.1.42").unwrap(), "192.168.1.42/32");
        assert_eq!(entry("::ffff:192.168.1.42/128").unwrap(), "192.168.1.42/32");
        assert_eq!(entry("::ffff:192.168.1.0/120").unwrap(), "192.168.1.0/24");
        assert_eq!(
            entry("::ffff:192.168.1.0/64"),
            Err(NotAnEntry::Wrong("::ffff:192.168.1.0/64".to_string())),
            "wider than IPv4 itself"
        );
        assert_eq!(
            address("::ffff:192.168.1.42"),
            Some("192.168.1.42".parse().unwrap())
        );
    }

    #[test]
    fn what_is_not_an_address_is_refused_naming_what_was_typed() {
        for text in [
            "printer.local",
            "192.168.1",
            "192.168.1.42/33",
            "fd00::/129",
            "192.168.1.0/x",
            "192.168.1.0/-1",
        ] {
            assert_eq!(entry(text), Err(NotAnEntry::Wrong(text.to_string())));
        }
        assert_eq!(entry("  "), Err(NotAnEntry::Missing));
    }

    #[test]
    fn what_is_in_the_way_is_told_apart_by_whether_it_is_there_and_which_holds_the_other() {
        let found = |covers| Overlap {
            name: "Lab".into(),
            shown: "10.0.0.0/8".into(),
            covers,
            ours: "10.1.2.3".into(),
        };
        assert_eq!(InTheWay::from(None), InTheWay::Gone);
        assert_eq!(
            InTheWay::from(Some(found(true))),
            InTheWay::Covers(found(true))
        );
        assert_eq!(
            InTheWay::from(Some(found(false))),
            InTheWay::Inside(found(false))
        );
    }

    #[test]
    fn a_report_that_is_not_an_address_is_none() {
        assert_eq!(address("unknown"), None);
        assert_eq!(address(""), None);
        assert_eq!(address("192.168.1.42:5000"), None);
    }

    fn at(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn an_entry_covers_the_addresses_inside_it_and_no_others() {
        let range = Network::parse("192.168.1.40/29").unwrap();
        assert!(range.covers(at("192.168.1.40")));
        assert!(range.covers(at("192.168.1.47")));
        assert!(!range.covers(at("192.168.1.48")));
        assert!(
            range.covers(at("::ffff:192.168.1.42")),
            "IPv4 written as IPv6"
        );
        assert!(!range.covers(at("fd00::1")));
        let one = Network::parse("fd00::42/128").unwrap();
        assert!(one.covers(at("fd00::42")));
        assert!(!one.covers(at("fd00::43")));
        let all = Network::parse("0.0.0.0/0").unwrap();
        assert!(all.covers(at("203.0.113.9")));
        assert!(!all.covers(at("::1")));
        assert!(Network::parse("::/0").unwrap().covers(at("::1")));
    }

    #[test]
    fn an_entry_postgres_did_not_write_is_none() {
        for text in ["192.168.1.0", "192.168.1.0/33", "printer/24", "fd00::/129"] {
            assert_eq!(Network::parse(text), None, "{text}");
        }
    }
}
