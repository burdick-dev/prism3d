//! Load operator-approved S3 slots and their key from one private mount.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read as _};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use super::{BucketCustody, ProtectedBucket, S3Deployment, S3Transport};
use prism3d_contracts::storage::objects_v1::StorageError;
use rustix::fs::{self, Mode};
use rustix::io::Errno;
use serde::Deserialize;

const KEY: &str = "key";
const SLOTS: &str = "slots.json";
const MAX_KEY_FILE_BYTES: u64 = 128;
const MAX_SLOT_FILE_BYTES: u64 = 64 * 1024;

/// An invalid deployment mount, key or slot definition.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("S3 deployment configuration must name a mounted absolute directory")]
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

/// Load both files from the same deployment generation, never from the browser.
///
/// # Errors
/// Refuses unsafe paths, invalid slots and unreadable or invalid keys.
pub async fn load(directory: PathBuf) -> Result<S3Deployment, Error> {
    let (slots, key) = tokio::task::spawn_blocking(move || read_mount(&directory))
        .await
        .map_err(io::Error::other)??;
    let buckets = protected_slots(&slots)?;
    // Decoder diagnostics can contain bytes from the private key.
    let key = str::from_utf8(&key).ok().ok_or(Error::Key)?;
    let mut decoded = [0; 32];
    if hex::decode_to_slice(key.trim(), &mut decoded).is_err() {
        return Err(Error::Key);
    }
    Ok(S3Deployment::new(decoded, buckets))
}

fn read_mount(path: &Path) -> Result<(Vec<u8>, Vec<u8>), Error> {
    if !path.is_absolute()
        || path.parent().is_none()
        || path
            .components()
            .any(|component| component == Component::ParentDir)
    {
        return Err(Error::Directory);
    }
    let mount = crate::directory(path)?;
    let mount = projected_generation(mount)?;
    Ok((
        read(&mount, SLOTS, MAX_SLOT_FILE_BYTES)?,
        read(&mount, KEY, MAX_KEY_FILE_BYTES)?,
    ))
}

// Kubernetes rotates the ..data link between timestamped direct children of
// the mount. Pin one generation for both files; never follow the two per-file
// aliases (or a link at the generation itself).
fn projected_generation(mount: File) -> io::Result<File> {
    let target = match fs::readlinkat(&mount, "..data", Vec::new()) {
        Ok(target) => target,
        Err(Errno::NOENT) => return Ok(mount), // Compose mounts the two files directly.
        Err(error) => return Err(error.into()),
    };
    let name = target.to_bytes();
    let Some(timestamp) = name.strip_prefix(b"..") else {
        return Err(io::ErrorKind::InvalidData.into());
    };
    if !timestamp.first().is_some_and(u8::is_ascii_digit)
        || !timestamp
            .iter()
            .all(|b| b.is_ascii_digit() || matches!(b, b'_' | b'.'))
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let pinned = fs::openat(
        &mount,
        OsStr::from_bytes(name),
        crate::directory_flags(),
        Mode::empty(),
    )?;
    Ok(pinned.into())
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

fn read(mount: &File, name: &str, max_bytes: u64) -> io::Result<Vec<u8>> {
    let file = crate::regular_file(mount, OsStr::new(name))?;
    let mut raw = Vec::new();
    file.take(max_bytes + 1).read_to_end(&mut raw)?;
    if u64::try_from(raw.len()).is_ok_and(|len| len <= max_bytes) {
        Ok(raw)
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[tokio::test]
    async fn a_projected_secret_uses_one_pinned_generation_for_both_files() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().canonicalize().unwrap();
        let first = "..2026_12_23_15_00_00.000000001";
        let next = "..2026_12_23_15_01_00.000000002";
        for (generation, digit) in [(first, "0"), (next, "1")] {
            let directory = path.join(generation);
            std::fs::create_dir(&directory).unwrap();
            std::fs::write(directory.join(SLOTS), "{}").unwrap();
            std::fs::write(directory.join(KEY), digit.repeat(64)).unwrap();
        }
        symlink("..data/slots.json", path.join(SLOTS)).unwrap();
        symlink("..data/key", path.join(KEY)).unwrap();
        symlink(first, path.join("..data")).unwrap();
        assert!(load(path.clone()).await.is_ok());

        let pinned = projected_generation(crate::directory(&path).unwrap()).unwrap();
        symlink(next, path.join("..data_tmp")).unwrap();
        std::fs::rename(path.join("..data_tmp"), path.join("..data")).unwrap();
        assert_eq!(
            read(&pinned, KEY, MAX_KEY_FILE_BYTES).unwrap(),
            b"0".repeat(64)
        );
        let (_, current) = read_mount(&path).unwrap();
        assert_eq!(current, b"1".repeat(64));
    }

    #[tokio::test]
    async fn refuses_symbolic_links_outside_the_supported_projection_layout() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().canonicalize().unwrap();
        let mount = path.join("mount");
        let sibling = path.join("sibling");
        std::fs::create_dir(&mount).unwrap();
        std::fs::create_dir(&sibling).unwrap();
        std::fs::write(sibling.join(KEY), "0".repeat(64)).unwrap();
        std::fs::write(sibling.join(SLOTS), "{}").unwrap();

        let linked_mount = path.join("linked-mount");
        symlink(&sibling, &linked_mount).unwrap();
        assert!(matches!(load(linked_mount).await, Err(Error::Read(_))));
        symlink(sibling.join(KEY), mount.join(KEY)).unwrap();
        std::fs::write(mount.join(SLOTS), "{}").unwrap();
        assert!(matches!(load(mount.clone()).await, Err(Error::Read(_))));
        assert_invalid_generation(&mount, &sibling).await;
    }

    async fn assert_invalid_generation(mount: &Path, sibling: &Path) {
        let projection = mount.join("..data");
        for target in [
            Path::new("../sibling"),
            sibling,
            Path::new("..2026_12_23/../sibling"),
        ] {
            symlink(target, &projection).unwrap();
            assert!(matches!(load(mount.into()).await, Err(Error::Read(_))));
            std::fs::remove_file(&projection).unwrap();
        }
        let generation = "..2026_12_23_15_00_00.000000001";
        symlink(sibling, mount.join(generation)).unwrap();
        symlink(generation, &projection).unwrap();
        assert!(matches!(load(mount.into()).await, Err(Error::Read(_))));
        std::fs::remove_file(&projection).unwrap();
        std::fs::create_dir(&projection).unwrap();
        assert!(matches!(load(mount.into()).await, Err(Error::Read(_))));
    }

    #[tokio::test]
    async fn deployment_requires_an_absolute_mount_without_parent_traversal() {
        for path in ["relative-s3", "/", "/deployment/../s3"] {
            assert!(matches!(
                load(PathBuf::from(path)).await,
                Err(Error::Directory)
            ));
        }
    }

    #[tokio::test]
    async fn both_files_in_the_configured_mount_are_required() {
        let mount = tempfile::tempdir().unwrap();
        let path = mount.path().canonicalize().unwrap();
        tokio::fs::write(path.join("key"), "0".repeat(64))
            .await
            .unwrap();
        assert!(matches!(
            load(path.clone()).await,
            Err(Error::Read(error)) if error.kind() == io::ErrorKind::NotFound
        ));
        tokio::fs::remove_file(path.join("key")).await.unwrap();
        tokio::fs::write(path.join("slots.json"), "{}")
            .await
            .unwrap();
        assert!(matches!(
            load(path).await,
            Err(Error::Read(error)) if error.kind() == io::ErrorKind::NotFound
        ));
    }

    #[tokio::test]
    async fn mounted_key_must_be_utf8_and_decode_to_exactly_32_bytes() {
        let mount = tempfile::tempdir().unwrap();
        let path = mount.path().canonicalize().unwrap();
        tokio::fs::write(path.join("slots.json"), "{}")
            .await
            .unwrap();
        for bad_key in [&[0xff; 64][..], &[b'g'; 64], &[b'0'; 63]] {
            tokio::fs::write(path.join("key"), bad_key).await.unwrap();
            assert!(matches!(load(path.clone()).await, Err(Error::Key)));
        }
    }

    #[tokio::test]
    async fn both_mount_files_reject_an_oversized_otherwise_valid_document() {
        let mount = tempfile::tempdir().unwrap();
        let path = mount.path().canonicalize().unwrap();
        // Parsers accept this whitespace, but the mount must still bound their input.
        let key = "0".repeat(64);
        tokio::fs::write(path.join("key"), &key).await.unwrap();
        tokio::fs::write(
            path.join("slots.json"),
            format!("{{}}{}", " ".repeat(65_535)),
        )
        .await
        .unwrap();
        assert!(matches!(
            load(path.clone()).await,
            Err(Error::Read(error)) if error.kind() == io::ErrorKind::InvalidData
        ));
        tokio::fs::write(path.join("slots.json"), "{}")
            .await
            .unwrap();
        tokio::fs::write(path.join("key"), format!("{key}{}", " ".repeat(65)))
            .await
            .unwrap();
        assert!(matches!(
            load(path).await,
            Err(Error::Read(error)) if error.kind() == io::ErrorKind::InvalidData
        ));
    }

    #[test]
    fn deployment_refuses_slot_keys_that_are_not_short_portable_identifiers() {
        let slot = r#"{"endpoint":"https://isolated.test","region":"us-east-1","bucket":"private-bucket",
            "maximum_bytes":123,"bucket_replacement_excluded":true}"#;
        for key in ["", "archive/library", &"a".repeat(81)] {
            assert!(matches!(
                protected_slots(format!(r#"{{"{key}":{slot}}}"#).as_bytes()),
                Err(Error::SlotKey)
            ));
        }
    }

    #[test]
    fn deployment_must_explicitly_allow_private_http() {
        let slot = r#""endpoint":"http://isolated.test","region":"us-east-1","bucket":"private-bucket",
            "maximum_bytes":123,"bucket_replacement_excluded":true"#;
        assert!(matches!(
            protected_slots(format!(r#"{{"archive":{{{slot}}}}}"#).as_bytes()),
            Err(Error::Destination(StorageError::Conflict))
        ));
        assert_eq!(
            protected_slots(
                format!(r#"{{"archive":{{{slot},"transport":"trusted_private_http"}}}}"#)
                    .as_bytes()
            )
            .unwrap()
            .into_keys()
            .collect::<Vec<_>>(),
            ["archive"]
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
