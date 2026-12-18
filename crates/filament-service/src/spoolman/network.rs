//! Addresses as the Spoolman-compatible API's allowlist reads them (ADR 0014): an entry, which is
//! one address or a CIDR range, and the caller's address the proxy reports.

use std::net::IpAddr;

/// An entry as Postgres reads it into a `cidr`, once `network()` clears its host bits: one address
/// is a range of one. An IPv4 address written as IPv6 is read as IPv4.
pub fn entry(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Give the address.".into());
    }
    let wrong = || {
        format!(
            "{text} is not an address. Write one such as 192.168.1.42, or a range such as \
             192.168.1.40/29."
        )
    };
    let (address, prefix) = match text.split_once('/') {
        Some((address, prefix)) => (address, Some(prefix)),
        None => (text, None),
    };
    let written = address.trim().parse::<IpAddr>().map_err(|_| wrong())?;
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

/// The caller's address, from the header the proxy sets, or `None` when it is not one.
pub fn caller(header: &str) -> Option<IpAddr> {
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
        assert!(
            entry("::ffff:192.168.1.0/64").is_err(),
            "wider than IPv4 itself"
        );
        assert_eq!(
            caller("::ffff:192.168.1.42"),
            Some("192.168.1.42".parse().unwrap())
        );
    }

    #[test]
    fn what_is_not_an_address_is_refused_with_an_example() {
        for text in [
            "printer.local",
            "192.168.1",
            "192.168.1.42/33",
            "fd00::/129",
            "192.168.1.0/x",
            "192.168.1.0/-1",
        ] {
            let refused = entry(text).unwrap_err();
            assert!(refused.contains("192.168.1.40/29"), "{text}: {refused}");
        }
        assert_eq!(entry("  ").unwrap_err(), "Give the address.");
    }

    #[test]
    fn a_caller_that_is_not_an_address_is_none() {
        assert_eq!(caller("unknown"), None);
        assert_eq!(caller(""), None);
        assert_eq!(caller("192.168.1.42:5000"), None);
    }
}
