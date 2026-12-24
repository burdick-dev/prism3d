//! SQLite matches inclusive, big-endian bounds within one address family.

use std::net::IpAddr;

use sea_query::{Expr, ExprTrait, Order, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, SqlitePool};
use uuid::Uuid;

use super::{List, Overlap};
use crate::network::{Network, entry};

pub(super) const SHOWN: &str = "case when (network_family = 4 and network like '%/32') \
    or (network_family = 6 and network like '%/128') then substr(network, 1, instr(network, '/')-1) \
    else network end";

pub(crate) const ENTRY_COLUMNS: [&str; 6] = [
    "id",
    "network",
    "network_family",
    "network_first",
    "network_last",
    "name",
];

/// The canonical display text and the inclusive bounds used by the SQLite exclusion triggers.
pub(crate) struct Cidr {
    first: IpAddr,
    last: IpAddr,
    prefix: u8,
}

impl Cidr {
    pub(crate) fn from_input(text: &str) -> sqlx::Result<Self> {
        entry(text)
            .ok()
            .and_then(|text| Network::parse(&text))
            .map(|network| {
                let (first, last) = network.bounds();
                Self {
                    first,
                    last,
                    prefix: network.prefix,
                }
            })
            .ok_or_else(|| sqlx::Error::Protocol("invalid CIDR in network store".into()))
    }

    pub(crate) fn host(address: IpAddr) -> Self {
        let address = address.to_canonical();
        Self {
            first: address,
            last: address,
            prefix: if address.is_ipv4() { 32 } else { 128 },
        }
    }

    pub(crate) fn text(&self) -> String {
        format!("{}/{}", self.first, self.prefix)
    }

    fn display(&self) -> String {
        if self.prefix == Self::host(self.first).prefix {
            self.first.to_string()
        } else {
            self.text()
        }
    }

    fn family(&self) -> i32 {
        if self.first.is_ipv4() { 4 } else { 6 }
    }

    /// The proxy walk and the database exclusion must agree on the addresses it trusts.
    pub(crate) fn matches_bounds(&self, family: i32, first: &[u8], last: &[u8]) -> bool {
        self.family() == family && octets(self.first) == first && octets(self.last) == last
    }

    pub(crate) fn entry(&self, id: Uuid, name: &str) -> [Expr; 6] {
        [
            Expr::val(id),
            Expr::val(self.text()),
            Expr::val(self.family()),
            Expr::val(octets(self.first)),
            Expr::val(octets(self.last)),
            Expr::val(name),
        ]
    }

    pub(crate) fn overlaps(&self) -> Expr {
        Expr::col("network_family")
            .eq(self.family())
            .and(Expr::col("network_first").lte(octets(self.last)))
            .and(Expr::col("network_last").gte(octets(self.first)))
    }

    pub(crate) fn exists_in(&self, list: List) -> Expr {
        Expr::exists(
            Query::select()
                .column("id")
                .from(list.table())
                .and_where(self.overlaps())
                .take(),
        )
    }

    fn covered_by(&self) -> Expr {
        Expr::col("network_first")
            .lte(octets(self.first))
            .and(Expr::col("network_last").gte(octets(self.last)))
    }
}

fn octets(address: IpAddr) -> Vec<u8> {
    match address {
        IpAddr::V4(address) => address.octets().to_vec(),
        IpAddr::V6(address) => address.octets().to_vec(),
    }
}

/// The explanation is read after rollback, so the original blocker may have disappeared.
pub(super) async fn overlap(
    pool: &SqlitePool,
    list: List,
    networks: &[&str],
) -> sqlx::Result<Option<Overlap>> {
    for text in networks {
        let network = Cidr::from_input(text)?;
        let (sql, args) = Query::select()
            .column("name")
            .expr_as(Expr::cust(SHOWN), "shown")
            .expr_as(network.covered_by(), "covers")
            .expr_as(Expr::val(network.display()), "ours")
            .from(list.table())
            .and_where(network.overlaps())
            .order_by_columns([("created_at", Order::Asc), ("id", Order::Asc)])
            .limit(1)
            .build_sqlx(sea_query::SqliteQueryBuilder);
        if let Some(found) = sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_optional(pool)
            .await?
        {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cidr_text_and_binary_bounds_are_normalized_together() {
        let mapped = Cidr::from_input("::ffff:192.168.5.27/120").unwrap();
        assert_eq!(mapped.text(), "192.168.5.0/24");
        assert!(mapped.matches_bounds(4, &[192, 168, 5, 0], &[192, 168, 5, 255]));

        let ipv4 = Cidr::from_input("192.168.5.27/0").unwrap();
        assert_eq!(ipv4.text(), "0.0.0.0/0");
        assert!(ipv4.matches_bounds(4, &[0; 4], &[255; 4]));
        assert!(!ipv4.matches_bounds(6, &[0; 4], &[255; 4]));

        let ipv6 = Cidr::from_input("fd80:1234::1ff/120").unwrap();
        assert_eq!(ipv6.text(), "fd80:1234::100/120");
        let first: u128 = 0xfd80_1234_0000_0000_0000_0000_0000_0100;
        let last: u128 = 0xfd80_1234_0000_0000_0000_0000_0000_01ff;
        assert!(ipv6.matches_bounds(6, &first.to_be_bytes(), &last.to_be_bytes()));
    }
}
