use std::net::{Ipv4Addr, Ipv6Addr};

use aws_sdk_s3::config::http::HttpRequest;
use prism3d_contracts::storage::objects_v1::StorageError;
use sha2::{Digest, Sha256};

/// Transport security required by trusted deployment configuration.
#[derive(Clone, Copy, Debug, Default)]
pub enum S3Transport {
    /// Require HTTPS.
    #[default]
    Tls,
    /// Explicitly allow HTTP only on an isolated trusted private network.
    TrustedPrivateHttp,
}

/// One explicit path-style destination supplied by trusted deployment code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Destination {
    endpoint: String,
    region: String,
    bucket: String,
}

impl Destination {
    /// Validate a credential-free HTTP(S) origin, signing region, and general-purpose bucket.
    ///
    /// # Errors
    ///
    /// Returns `Conflict` for an invalid endpoint, region, or bucket.
    pub(crate) fn new(
        endpoint: &str,
        region: &str,
        bucket: &str,
        transport: S3Transport,
    ) -> Result<Self, StorageError> {
        let endpoint = canonical_endpoint(endpoint).ok_or(StorageError::Conflict)?;
        if !valid_region(region)
            || !valid_bucket(bucket)
            || matches!(transport, S3Transport::Tls) && !endpoint.starts_with("https://")
        {
            return Err(StorageError::Conflict);
        }
        Ok(Self {
            endpoint,
            region: region.into(),
            bucket: bucket.into(),
        })
    }

    /// Identify the saved configuration, not a physical bucket or an incarnation of it.
    pub(crate) fn fingerprint(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(b"prism3d.storage.s3.destination.v1\0");
        // Validated components cannot contain NUL, so boundaries are unambiguous.
        for part in [self.endpoint(), self.bucket(), self.region()] {
            hash.update(part);
            hash.update([0]);
        }
        hash.finalize().into()
    }

    pub(crate) fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub(crate) fn region(&self) -> &str {
        &self.region
    }

    pub(crate) fn bucket(&self) -> &str {
        &self.bucket
    }
}

fn canonical_endpoint(endpoint: &str) -> Option<String> {
    let (scheme, authority) = endpoint.split_once("://")?;
    let (scheme, default_port) = if scheme.eq_ignore_ascii_case("http") {
        ("http", 80)
    } else if scheme.eq_ignore_ascii_case("https") {
        ("https", 443)
    } else {
        return None;
    };
    let authority = authority.strip_suffix('/').unwrap_or(authority);
    // Check the raw authority before parsing, which can discard path or fragment evidence.
    if authority.len() > 260 || authority.contains(['@', '/', '\\', '?', '#', '%']) {
        return None;
    }
    let origin = format!("{scheme}://{authority}");
    let request = HttpRequest::get(origin).ok()?.try_into_http1x().ok()?;
    let authority = request.uri().authority()?;
    let host = authority.host();
    let normalized = canonical_host(host)?;
    match authority.port_u16() {
        None if authority.as_str() == host => Some(format!("{scheme}://{normalized}")),
        Some(0) | None => None,
        Some(port) if port == default_port => Some(format!("{scheme}://{normalized}")),
        Some(port) => Some(format!("{scheme}://{normalized}:{port}")),
    }
}

fn canonical_host(host: &str) -> Option<String> {
    if let Some(ip) = host.strip_prefix('[').and_then(|ip| ip.strip_suffix(']')) {
        return Some(format!("[{}]", ip.parse::<Ipv6Addr>().ok()?));
    }
    let name = host.strip_suffix('.').unwrap_or(host);
    (name.len() <= 253
        && name
            .split('.')
            .all(|label| valid_label(label, 63, |c| c.is_ascii_alphanumeric())))
    .then(|| host.to_ascii_lowercase())
}

fn valid_bucket(bucket: &str) -> bool {
    (3..=63).contains(&bucket.len())
        && bucket
            .split('.')
            .all(|label| valid_label(label, 63, lowercase_alphanumeric))
        && bucket.parse::<Ipv4Addr>().is_err()
        && !["--x-s3", "--ol-s3", "-s3alias", ".mrap", "--table-s3"]
            .iter()
            .any(|suffix| bucket.ends_with(suffix))
}

fn valid_region(region: &str) -> bool {
    valid_label(region, 64, lowercase_alphanumeric)
}

fn valid_label(label: &str, max: usize, alphanumeric: fn(char) -> bool) -> bool {
    label.len() <= max
        && label.starts_with(alphanumeric)
        && label.ends_with(alphanumeric)
        && label.chars().all(|c| alphanumeric(c) || c == '-')
}

fn lowercase_alphanumeric(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit()
}
