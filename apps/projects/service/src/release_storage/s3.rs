use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use prism3d_contracts::storage::objects_v1::StorageError;
use prism3d_storage::registry::{BucketCustody, ProtectedBucket, S3Deployment, S3Transport};
use serde::Deserialize;
use tokio::io::AsyncReadExt as _;

const KEY: &str = "key";
const SLOTS: &str = "slots.json";
const MAX_KEY_FILE_BYTES: u64 = 128;
const MAX_SLOT_FILE_BYTES: u64 = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("PROJECT_STORAGE_S3_DIR must name a mounted absolute directory")]
    Directory,
    #[error("could not read private S3 deployment configuration")]
    Read(#[from] io::Error),
    #[error("S3 deployment key must contain 64 hexadecimal digits")]
    Key,
    #[error("invalid trusted S3 slots.json (line {line}, column {column})")]
    Slots {
        line: usize,
        column: usize,
        #[source]
        cause: serde_json::Error,
    },
    #[error("invalid trusted S3 slot key")]
    SlotKey,
    #[error("invalid endpoint, region, bucket or byte budget in a trusted S3 slot")]
    Destination(#[source] StorageError),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    endpoint: String,
    region: String,
    bucket: String,
    maximum_bytes: u64,
    bucket_replacement_excluded: bool,
    #[serde(default)]
    transport: Transport,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Transport {
    #[default]
    Tls,
    TrustedPrivateHttp,
}

impl From<Transport> for S3Transport {
    fn from(transport: Transport) -> Self {
        match transport {
            Transport::Tls => Self::Tls,
            Transport::TrustedPrivateHttp => Self::TrustedPrivateHttp,
        }
    }
}

struct DeploymentCustody {
    bucket_replacement_excluded: bool,
}

impl BucketCustody for DeploymentCustody {
    fn check(&self) -> Result<(), StorageError> {
        // An operational assertion, not inferred from HTTPS, credentials or a
        // marker. Stop the service before changing it or altering the bucket.
        self.bucket_replacement_excluded
            .then_some(())
            .ok_or(StorageError::Unavailable)
    }
}

pub(super) async fn load(directory: PathBuf) -> Result<S3Deployment, Error> {
    if !directory.is_absolute()
        || directory.parent().is_none()
        || directory
            .components()
            .any(|part| part == std::path::Component::ParentDir)
    {
        return Err(Error::Directory);
    }
    let slots = read(&directory.join(SLOTS), MAX_SLOT_FILE_BYTES).await?;
    let buckets = protected_slots(&slots)?;
    let key = read(&directory.join(KEY), MAX_KEY_FILE_BYTES).await?;
    let key = str::from_utf8(&key).map_err(|_| Error::Key)?;
    let mut decoded = [0; 32];
    hex::decode_to_slice(key.trim(), &mut decoded).map_err(|_| Error::Key)?;
    Ok(S3Deployment::new(decoded, buckets))
}

fn protected_slots(raw: &[u8]) -> Result<BTreeMap<String, ProtectedBucket>, Error> {
    let slots: BTreeMap<String, Slot> =
        serde_json::from_slice(raw).map_err(|cause| Error::Slots {
            line: cause.line(),
            column: cause.column(),
            cause,
        })?;
    slots
        .into_iter()
        .map(|(key, slot)| {
            if key.is_empty()
                || key.len() > 80
                || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            {
                return Err(Error::SlotKey);
            }
            let bucket = ProtectedBucket::new(
                &slot.endpoint,
                &slot.region,
                &slot.bucket,
                slot.maximum_bytes,
                Arc::new(DeploymentCustody {
                    bucket_replacement_excluded: slot.bucket_replacement_excluded,
                }),
                slot.transport.into(),
            )
            .map_err(Error::Destination)?;
            Ok((key, bucket))
        })
        .collect()
}

async fn read(path: &Path, max_bytes: u64) -> io::Result<Vec<u8>> {
    let file = tokio::fs::File::open(path).await?;
    let mut raw = Vec::new();
    file.take(max_bytes + 1).read_to_end(&mut raw).await?;
    if u64::try_from(raw.len()).is_ok_and(|len| len <= max_bytes) {
        Ok(raw)
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deployment_must_explicitly_allow_private_http() {
        let slot = r#""endpoint":"http://isolated.test","region":"us-east-1","bucket":"private-bucket",
            "maximum_bytes":123,"bucket_replacement_excluded":true"#;
        assert!(matches!(
            protected_slots(format!(r#"{{"archive":{{{slot}}}}}"#).as_bytes()),
            Err(Error::Destination(StorageError::Conflict))
        ));
        assert!(
            protected_slots(
                format!(r#"{{"archive":{{{slot},"transport":"trusted_private_http"}}}}"#)
                    .as_bytes()
            )
            .is_ok()
        );
    }

    #[test]
    fn supplying_a_slot_is_not_in_itself_evidence_of_custody() {
        let custody = DeploymentCustody {
            bucket_replacement_excluded: false,
        };
        assert_eq!(custody.check(), Err(StorageError::Unavailable));
        assert!(matches!(
            protected_slots(
                br#"{"archive":{"endpoint":"https://s3.test","region":"us-east-1",
                    "bucket":"private-bucket","maximum_bytes":123}}"#
            ),
            Err(Error::Slots { .. })
        ));
    }
}
