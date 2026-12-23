//! Manual camera addresses are validated both when configured and when
//! opened. Resolve once, check every answer, then pin the transport.

use std::net::{IpAddr, SocketAddr};

use url::{Host, Url};

use super::{Failure, WAIT};

// Unlike HTTP, url treats RTSP hosts as opaque. Parse those with the same
// rules as HTTP, including alternate IPv4 spellings and domain case.
fn host(url: &Url) -> Option<Host<String>> {
    if url.port() == Some(0) {
        return None;
    }
    let host = Host::parse(url.host_str()?).ok()?;
    let valid = match &host {
        Host::Domain(name) => hostname(name),
        Host::Ipv4(ip) => unicast((*ip).into()),
        Host::Ipv6(ip) => unicast((*ip).into()),
    };
    valid.then_some(host)
}

pub(super) fn allowed(url: &Url) -> bool {
    host(url).is_some()
}

fn hostname(name: &str) -> bool {
    let name = name.strip_suffix('.').unwrap_or(name);
    name.len() <= 253 && name.split('.').all(valid_label)
}

fn valid_label(label: &str) -> bool {
    (1..=63).contains(&label.len())
        && !label.starts_with('-')
        && !label.ends_with('-')
        && label
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !matches!(
            label,
            "localhost"
                | "localhost4"
                | "localhost6"
                | "ip6-localhost"
                | "ip6-loopback"
                | "metadata"
                | "instance-data"
        )
}

fn unicast(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => !matches!(
            ip.octets(),
            [0 | 127 | 224.., ..] | [169, 254, ..] | [100, 100, 100, 200] | [168, 63, 129, 16]
        ),
        // Only native global unicast and ULA. Exclude transition prefixes
        // (Teredo and 6to4) and the AWS and Google metadata service ranges.
        IpAddr::V6(ip) => {
            let segments = ip.segments();
            (ip.is_unique_local() || (0x2000..=0x3fff).contains(&segments[0]))
                && !matches!(
                    segments,
                    [0x2001, 0, ..] | [0x2002, ..] | [0xfd00, 0xec2, ..] | [0xfd20, 0xce, ..]
                )
        }
    }
}

fn checked_peer(mut addresses: impl Iterator<Item = IpAddr>) -> Result<IpAddr, Failure> {
    let peer = addresses.next().ok_or(Failure::Unreachable)?;
    if !unicast(peer) || !addresses.all(unicast) {
        return Err(Failure::Unsupported);
    }
    Ok(peer)
}

pub(super) async fn resolve(url: &Url, fixture: Option<SocketAddr>) -> Result<IpAddr, Failure> {
    let name = match host(url).ok_or(Failure::Unsupported)? {
        Host::Ipv4(ip) => return Ok(ip.into()),
        Host::Ipv6(ip) => return Ok(ip.into()),
        Host::Domain(name) => name,
    };
    if let Some(peer) = fixture
        && name == "camera.invalid"
        && url.port() == Some(peer.port())
    {
        return Ok(peer.ip());
    }
    resolve_name(tokio::net::lookup_host((name.as_str(), 0))).await
}

async fn resolve_name(
    lookup: impl Future<Output = std::io::Result<impl Iterator<Item = SocketAddr>>>,
) -> Result<IpAddr, Failure> {
    let addresses = tokio::time::timeout(WAIT, lookup)
        .await
        .or(Err(Failure::Unreachable))?
        .or(Err(Failure::Unreachable))?;
    checked_peer(addresses.map(|address| address.ip()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_failed_dns_lookup_reports_an_unreachable_camera() {
        let lookup = std::future::ready(Err::<std::iter::Empty<SocketAddr>, _>(
            std::io::Error::from(std::io::ErrorKind::NotFound),
        ));
        assert_eq!(resolve_name(lookup).await, Err(Failure::Unreachable));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stalled_dns_lookup_reports_an_unreachable_camera_within_the_deadline() {
        let lookup = std::future::pending::<std::io::Result<std::iter::Empty<SocketAddr>>>();
        let resolution = resolve_name(lookup);
        tokio::pin!(resolution);
        assert!(futures::poll!(&mut resolution).is_pending());
        assert_eq!(
            tokio::time::timeout(WAIT * 2, resolution).await,
            Ok(Err(Failure::Unreachable))
        );
    }

    #[tokio::test]
    async fn validate_at_open_and_reject_even_one_unsafe_dns_answer() {
        for host in [
            "localhost",
            "127.1",
            "0x7f000001",
            "[::1]",
            "metadata.google.internal",
        ] {
            let url = Url::parse(&format!("rtsp://{host}/stream")).unwrap();
            assert_eq!(resolve(&url, None).await, Err(Failure::Unsupported));
        }
        for ip in ["192.168.1.10", "[fd00::10]"] {
            let url = Url::parse(&format!("http://{ip}/")).unwrap();
            let peer = resolve(&url, None).await.unwrap();
            assert!(super::super::pinned_http(&url, peer).is_some());
        }
        let camera = "10.0.0.4".parse().unwrap();
        let other = "fd00::4".parse().unwrap();
        assert_eq!(checked_peer([camera, other].into_iter()), Ok(camera));
        assert_eq!(checked_peer([].into_iter()), Err(Failure::Unreachable));
        for blocked in ["127.0.0.1", "::ffff:169.254.169.254", "fd20:ce::254"] {
            let blocked = blocked.parse().unwrap();
            assert_eq!(
                checked_peer([camera, blocked].into_iter()),
                Err(Failure::Unsupported)
            );
            assert_eq!(
                checked_peer([blocked, camera].into_iter()),
                Err(Failure::Unsupported)
            );
        }
    }
}
