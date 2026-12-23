#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use prism3d_storage::{
    OpenRootError, RootMarkerId, copy_exact_file, directory, open_verified_root, regular_file,
};
use uuid::Uuid;

const MARKER: &str = ".test-root";
const ROOT_ID: RootMarkerId = RootMarkerId(Uuid::from_u128(1));
const OTHER_ID: RootMarkerId = RootMarkerId(Uuid::from_u128(2));
const LEAF: &str = "backend-entry";
const BYTES: &[u8] = b"original bytes";

fn root() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    // macOS may put the temp directory below a symlink.
    let path = temp.path().canonicalize().unwrap().join("bound");
    fs::create_dir(&path).unwrap();
    fs::write(path.join(MARKER), ROOT_ID.0.to_string()).unwrap();
    (temp, path)
}

fn open(path: &Path) -> Result<File, OpenRootError> {
    open_verified_root(path, MARKER, ROOT_ID)
}

fn source(path: &Path) -> File {
    regular_file(open(path).unwrap(), LEAF.as_ref()).unwrap()
}

#[test]
fn a_verified_root_copies_the_exact_file_into_a_private_spool() {
    let (_temp, path) = root();
    fs::write(path.join(LEAF), BYTES).unwrap();
    let mut spool = tempfile::NamedTempFile::new().unwrap();
    copy_exact_file(source(&path), spool.as_file_mut(), BYTES.len() as u64).unwrap();
    assert_eq!(fs::read(spool.path()).unwrap(), BYTES);
    assert_eq!(fs::read(path.join(LEAF)).unwrap(), BYTES);
}

#[test]
fn a_missing_file_at_a_verified_root_is_not_an_unavailable_root() {
    let (_temp, path) = root();
    let dir = open(&path).unwrap();
    let error = regular_file(dir, LEAF.as_ref()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}

#[test]
fn a_reopened_root_does_not_follow_a_replacement_but_the_open_descriptor_stays_pinned() {
    let (_temp, path) = root();
    fs::write(path.join(LEAF), BYTES).unwrap();
    let dir = open(&path).unwrap();
    fs::rename(&path, path.with_file_name("old-root")).unwrap();

    assert!(matches!(
        open(&path),
        Err(OpenRootError::Unavailable(error)) if error.kind() == io::ErrorKind::NotFound
    ));
    assert!(!path.exists());

    fs::create_dir(&path).unwrap();
    // Even identical object bytes at the new path cannot identify the root.
    fs::write(path.join(LEAF), BYTES).unwrap();
    assert!(matches!(open(&path), Err(OpenRootError::WrongRoot(_))));
    assert!(!path.join(MARKER).exists());
    fs::write(path.join(MARKER), OTHER_ID.0.to_string()).unwrap();
    assert!(matches!(open(&path), Err(OpenRootError::WrongRoot(_))));
    fs::write(path.join(LEAF), b"replacement").unwrap();

    let mut bytes = Vec::new();
    regular_file(dir, LEAF.as_ref())
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(bytes, BYTES);
}

#[test]
fn unreadable_identity_is_not_reinitialized() {
    let (_temp, path) = root();
    let marker = path.join(MARKER);
    for bytes in ["bad".to_owned(), "z".repeat(36), "0".repeat(37)] {
        fs::write(&marker, &bytes).unwrap();
        assert!(matches!(open(&path), Err(OpenRootError::WrongRoot(_))));
        assert_eq!(fs::read(&marker).unwrap(), bytes.as_bytes());
    }
    let other = path.with_file_name("external-marker");
    fs::write(&other, ROOT_ID.0.to_string()).unwrap();
    fs::remove_file(&marker).unwrap();
    symlink(&other, &marker).unwrap();
    assert!(matches!(open(&path), Err(OpenRootError::WrongRoot(_))));
}

#[test]
fn a_root_must_be_absolute_dedicated_and_not_use_parent_traversal() {
    let (_temp, path) = root();
    for invalid in [PathBuf::from("/"), "bound".into(), path.join("..")] {
        assert_eq!(
            directory(&invalid).unwrap_err().kind(),
            io::ErrorKind::InvalidInput,
            "accepted {invalid:?} as a storage root"
        );
    }
}

#[test]
fn the_io_error_keeps_the_cause_of_a_failed_open_for_existing_callers() {
    let (_temp, path) = root();
    let missing = open(&path.join("missing")).unwrap_err();
    assert_eq!(io::Error::from(missing).kind(), io::ErrorKind::NotFound);
    let wrong = open_verified_root(&path, MARKER, OTHER_ID).unwrap_err();
    assert_eq!(io::Error::from(wrong).kind(), io::ErrorKind::InvalidData);
}

#[test]
fn root_components_and_file_leaves_do_not_follow_links() {
    let (_temp, path) = root();
    let outside = path.with_file_name("external-entry");
    fs::write(&outside, BYTES).unwrap();
    let alias = path.with_file_name("alias");
    symlink(path.parent().unwrap(), &alias).unwrap();
    assert!(matches!(
        open(&alias.join("bound")),
        Err(OpenRootError::Unavailable(_))
    ));

    let dir = open(&path).unwrap();
    fs::create_dir(path.join("folder")).unwrap();
    fs::write(path.join("folder").join(LEAF), BYTES).unwrap();
    assert_eq!(
        regular_file(&dir, "folder/backend-entry".as_ref())
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidInput
    );
    let entry = path.join(LEAF);
    symlink(&outside, &entry).unwrap();
    assert!(regular_file(&dir, LEAF.as_ref()).is_err());
    fs::remove_file(&entry).unwrap();
    fs::hard_link(&outside, &entry).unwrap();
    assert!(regular_file(&dir, LEAF.as_ref()).is_err());
}

#[test]
fn a_truncation_after_open_is_not_a_successful_copy() {
    let (_temp, path) = root();
    let entry = path.join(LEAF);
    fs::write(&entry, BYTES).unwrap();
    let file = source(&path);
    let size = file.metadata().unwrap().len();
    File::options()
        .write(true)
        .open(entry)
        .unwrap()
        .set_len(3)
        .unwrap();
    let mut spool = tempfile::tempfile().unwrap();
    assert_eq!(
        copy_exact_file(file, &mut spool, size).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(spool.metadata().unwrap().len(), 3);
}

#[test]
fn a_read_error_after_a_real_prefix_is_not_eof() {
    struct Disconnected;
    impl Read for Disconnected {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::ConnectionReset.into())
        }
    }

    let (_temp, path) = root();
    fs::write(path.join(LEAF), BYTES).unwrap();
    let file = source(&path).take(3).chain(Disconnected);
    let mut spool = tempfile::NamedTempFile::new().unwrap();
    let error = copy_exact_file(file, spool.as_file_mut(), 3).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ConnectionReset);
    assert_eq!(fs::read(spool.path()).unwrap(), &BYTES[..3]);
}

#[test]
fn an_overlong_source_cannot_fill_the_spool() {
    let (_temp, path) = root();
    fs::write(path.join(LEAF), BYTES).unwrap();
    let mut spool = tempfile::tempfile().unwrap();
    assert_eq!(
        copy_exact_file(source(&path), &mut spool, 3)
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(spool.metadata().unwrap().len(), 4);
    assert_eq!(
        copy_exact_file(source(&path), &mut spool, u64::MAX)
            .unwrap_err()
            .kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(spool.metadata().unwrap().len(), 4);
}
