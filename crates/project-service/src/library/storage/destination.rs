use serde::Serialize;
use sha2::{Digest, Sha256};

use super::super::credential_free_http_url;

#[derive(PartialEq, Eq, Serialize)]
pub(in crate::library) struct Destination {
    pub endpoint: Option<String>,
    pub bucket: String,
    pub region: String,
}

pub(in crate::library) type DestinationId = [u8; 32];

impl Destination {
    pub fn id(&self, mode: &str) -> DestinationId {
        Sha256::digest(self.context("prism3d.project-storage.destination.v1", mode)).into()
    }

    pub fn context(&self, domain: &str, mode: &str) -> Vec<u8> {
        // A tuple encodes optional endpoint and field boundaries unambiguously.
        serde_json::to_vec(&(domain, mode, &self.endpoint, &self.bucket, &self.region))
            .expect("serializing storage destination strings cannot fail")
    }

    pub fn normalized(mut self) -> Option<Self> {
        self.endpoint = canonical_endpoint(self.endpoint.as_deref())?;
        self.bucket = self.bucket.trim().to_owned();
        self.region = self.region.trim().to_ascii_lowercase();
        (valid_bucket(&self.bucket)
            && valid_region(&self.region)
            && (self.endpoint.is_some() || commercial_region(&self.region)))
        .then_some(self)
    }
}

pub(super) fn canonical_endpoint(endpoint: Option<&str>) -> Option<Option<String>> {
    let Some(endpoint) = endpoint else {
        return Some(None);
    };
    if endpoint.len() > 2048 || endpoint.chars().any(char::is_control) {
        return None;
    }
    let endpoint = endpoint.trim_matches(' ');
    if endpoint.is_empty() {
        return Some(None);
    }
    let (_, authority) = endpoint.split_once("://")?;
    // Check raw path before URL parsing erases dot segments.
    if authority
        .strip_suffix('/')
        .unwrap_or(authority)
        .contains(['/', '?', '#'])
    {
        return None;
    }
    Some(Some(
        credential_free_http_url(endpoint)?
            .origin()
            .ascii_serialization(),
    ))
}

fn valid_bucket(bucket: &str) -> bool {
    (3..=63).contains(&bucket.len())
        && bucket.split('.').all(|label| {
            label.starts_with(ascii_bucket_alphanumeric)
                && label.ends_with(ascii_bucket_alphanumeric)
                && label
                    .chars()
                    .all(|c| ascii_bucket_alphanumeric(c) || c == '-')
        })
        && bucket.parse::<std::net::Ipv4Addr>().is_err()
        && !["--x-s3", "--ol-s3", "-s3alias", ".mrap"]
            .iter()
            .any(|suffix| bucket.ends_with(suffix))
}

fn ascii_bucket_alphanumeric(c: char) -> bool {
    c.is_ascii_lowercase() || c.is_ascii_digit()
}

fn valid_region(region: &str) -> bool {
    (1..=64).contains(&region.len())
        && region.starts_with(ascii_bucket_alphanumeric)
        && region.ends_with(ascii_bucket_alphanumeric)
        && region
            .chars()
            .all(|c| ascii_bucket_alphanumeric(c) || c == '-')
}

fn commercial_region(region: &str) -> bool {
    if region == "aws-global" {
        return true;
    }
    // Commercial regional names have the form `xx-location-number`.
    // The China partition also uses that shape; other partitions do not.
    let mut parts = region.split('-');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(area), Some(location), Some(number), None) => {
            area != "cn"
                && area.len() == 2
                && area.bytes().all(|b| b.is_ascii_lowercase())
                && !location.is_empty()
                && location.bytes().all(|b| b.is_ascii_lowercase())
                && !number.is_empty()
                && number.bytes().all(|b| b.is_ascii_digit())
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::Destination;

    #[test]
    fn a_blank_endpoint_is_only_for_commercial_aws() {
        let destination = |region: &str| Destination {
            endpoint: Some(" ".into()),
            bucket: "projects".into(),
            region: region.into(),
        };
        for region in ["us-east-1", "aws-global"] {
            let normalized = destination(region).normalized().unwrap();
            assert!(normalized.endpoint.is_none());
            assert_eq!(normalized.region, region);
        }
        for region in [
            "cn-north-1",
            "aws-cn-global",
            "aws-iso-b-global",
            "us-gov-east-1",
        ] {
            assert!(destination(region).normalized().is_none(), "{region}");
        }
    }
}
