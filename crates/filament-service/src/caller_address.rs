//! The address a request to the Spoolman-compatible API or the public API came from (ADR 0025).
//! The bundled proxy sets two headers on each, replacing any the caller sent: the address the
//! request reached it from, and the `X-Forwarded-For` it arrived with. Past a proxy Settings
//! trusts, the address that proxy passed on is used, hop by hop from the end, until one that is
//! not trusted: that one is the caller. No other header is read.

use std::net::IpAddr;

use axum::http::HeaderMap;
use sqlx::PgPool;
use uuid::Uuid;

use crate::network;
use crate::network::Network;

/// The header the bundled proxy sets to the address a request reached it from.
pub const CLIENT_ADDRESS: &str = "x-prism3d-client-address";

/// The header the bundled proxy sets to the `X-Forwarded-For` a request arrived with, unchanged.
pub const FORWARDED_FOR: &str = "x-prism3d-forwarded-for";

/// The caller a walk found, and the trusted proxies it passed through to get there.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Walked {
    pub caller: Option<IpAddr>,
    pub through: Vec<Uuid>,
}

/// The address a request reached the bundled proxy from, or `None` without one.
pub fn peer(headers: &HeaderMap) -> Option<IpAddr> {
    headers
        .get(CLIENT_ADDRESS)
        .and_then(|value| value.to_str().ok())
        .and_then(network::address)
}

/// Follows `forwarded`, an `X-Forwarded-For` list, back from `peer` through the `trusted`
/// proxies. A hop that is not an address ends the walk with no caller: what the proxy passed on
/// can't be read, so nothing it passed on is used.
pub fn walk(peer: IpAddr, forwarded: Option<&str>, trusted: &[(Uuid, Network)]) -> Walked {
    let mut hops: Vec<&str> = forwarded
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|hop| !hop.is_empty())
        .collect();
    let mut walked = Walked {
        caller: Some(peer.to_canonical()),
        through: Vec::new(),
    };
    while let Some(at) = walked.caller {
        let Some((proxy, _)) = trusted.iter().find(|(_, network)| network.covers(at)) else {
            break;
        };
        let Some(hop) = hops.pop() else {
            // A trusted proxy that passed nothing on made the request itself.
            break;
        };
        walked.through.push(*proxy);
        walked.caller = network::address(hop);
    }
    walked
}

/// The address the request with `headers` came from, as the trusted proxies pass it on, noting
/// when each proxy it passed through last did; `None` when it can't be told.
pub async fn caller(pool: &PgPool, headers: &HeaderMap) -> Result<Option<IpAddr>, sqlx::Error> {
    let Some(peer) = peer(headers) else {
        return Ok(None);
    };
    let rows: Vec<(Uuid, String)> = sqlx::query_as("select id, network::text from trusted_proxies")
        .fetch_all(pool)
        .await?;
    let trusted: Vec<(Uuid, Network)> = rows
        .iter()
        .filter_map(|(id, text)| Network::parse(text).map(|network| (*id, network)))
        .collect();
    let forwarded = headers
        .get(FORWARDED_FOR)
        .and_then(|value| value.to_str().ok());
    let walked = walk(peer, forwarded, &trusted);
    if !walked.through.is_empty() {
        sqlx::query("update trusted_proxies set last_forwarded_at = now() where id = any($1)")
            .bind(&walked.through)
            .execute(pool)
            .await?;
    }
    Ok(walked.caller)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn proxy(number: u128, text: &str) -> (Uuid, Network) {
        (Uuid::from_u128(number), Network::parse(text).unwrap())
    }

    #[test]
    fn with_no_trusted_proxy_the_peer_is_the_caller_whatever_it_forwards() {
        let walked = walk(at("192.168.1.42"), Some("203.0.113.9"), &[]);
        assert_eq!(walked.caller, Some(at("192.168.1.42")));
        assert!(walked.through.is_empty());
    }

    #[test]
    fn past_a_trusted_proxy_the_address_it_passed_on_is_the_caller() {
        let trusted = [proxy(1, "192.168.1.5/32")];
        let walked = walk(at("192.168.1.5"), Some("100.101.2.3"), &trusted);
        assert_eq!(walked.caller, Some(at("100.101.2.3")));
        assert_eq!(walked.through, [Uuid::from_u128(1)]);
    }

    #[test]
    fn a_caller_can_not_claim_an_address_ahead_of_the_trusted_proxies() {
        // The caller wrote 10.0.0.1 itself; the trusted proxy appended the address it saw.
        let trusted = [proxy(1, "192.168.1.5/32")];
        let walked = walk(at("192.168.1.5"), Some("10.0.0.1, 203.0.113.9"), &trusted);
        assert_eq!(walked.caller, Some(at("203.0.113.9")));
    }

    #[test]
    fn the_walk_goes_back_through_each_trusted_hop() {
        let trusted = [proxy(1, "127.0.0.1/32"), proxy(2, "192.168.1.0/29")];
        let walked = walk(at("127.0.0.1"), Some("100.70.12.9,192.168.1.5"), &trusted);
        assert_eq!(walked.caller, Some(at("100.70.12.9")));
        assert_eq!(walked.through, [Uuid::from_u128(1), Uuid::from_u128(2)]);
    }

    #[test]
    fn a_trusted_proxy_that_passed_nothing_on_is_the_caller() {
        let trusted = [proxy(1, "::1/128")];
        let walked = walk(at("::1"), None, &trusted);
        assert_eq!(walked.caller, Some(at("::1")));
        assert!(walked.through.is_empty());
        assert_eq!(
            walk(at("::1"), Some(" , "), &trusted).caller,
            Some(at("::1"))
        );
    }

    #[test]
    fn a_hop_that_is_not_an_address_leaves_no_caller() {
        let trusted = [proxy(1, "192.168.1.5/32")];
        let walked = walk(at("192.168.1.5"), Some("unknown"), &trusted);
        assert_eq!(walked.caller, None);
        assert_eq!(walked.through, [Uuid::from_u128(1)]);
        assert_eq!(
            walk(at("192.168.1.5"), Some("100.101.2.3:4711"), &trusted).caller,
            None
        );
    }

    #[test]
    fn an_ipv4_peer_written_as_ipv6_is_matched_as_ipv4() {
        let trusted = [proxy(1, "192.168.1.5/32")];
        let walked = walk(at("::ffff:192.168.1.5"), Some("100.101.2.3"), &trusted);
        assert_eq!(walked.caller, Some(at("100.101.2.3")));
    }

    #[test]
    fn the_peer_comes_only_from_the_bundled_proxy_s_header() {
        let mut headers = HeaderMap::new();
        assert_eq!(peer(&headers), None);
        headers.insert("x-forwarded-for", "192.168.1.42".parse().unwrap());
        assert_eq!(peer(&headers), None);
        headers.insert(CLIENT_ADDRESS, "::ffff:192.168.1.42".parse().unwrap());
        assert_eq!(peer(&headers), Some(at("192.168.1.42")));
    }
}
