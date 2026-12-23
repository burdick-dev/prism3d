#![cfg(all(feature = "registry", any(target_os = "linux", target_os = "macos")))]

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use prism3d_contracts::storage::objects_v1::LocationId;
use prism3d_storage::registry::{LocalRegistry, Location, RegistryError};
use prism3d_storage::regular_file;
use sqlx::PgPool;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use uuid::Uuid;

const MARKER: &str = ".prism3d-storage";
const ROOT: &str = "primary";
const OTHER: &str = "secondary";
const SAMPLE: &str = "sample";
const BYTES: &[u8] = b"bytes at the original binding";

#[derive(Clone, Copy)]
enum Engine {
    Sqlite,
    Postgres,
}

enum Database {
    Sqlite(PathBuf),
    Postgres(test_support::Postgres),
}

struct Fixture {
    _temp: tempfile::TempDir,
    database: Database,
    roots: BTreeMap<String, PathBuf>,
}

impl Fixture {
    async fn new(engine: Engine) -> Self {
        let temp = tempfile::tempdir().unwrap();
        // In particular, do not pass macOS's temporary-directory symlink.
        let base = temp.path().canonicalize().unwrap();
        let roots = [ROOT, OTHER].map(|key| {
            let path = base.join(key);
            fs::create_dir(&path).unwrap();
            (key.to_owned(), path)
        });
        let database = match engine {
            Engine::Sqlite => Database::Sqlite(base.join("storage.sqlite")),
            Engine::Postgres => Database::Postgres(test_support::postgres().await),
        };
        Self {
            _temp: temp,
            database,
            roots: roots.into(),
        }
    }

    async fn connect(&self) -> LocalRegistry {
        self.connect_with(self.roots.clone()).await
    }

    async fn connect_with(&self, roots: BTreeMap<String, PathBuf>) -> LocalRegistry {
        match &self.database {
            Database::Sqlite(path) => {
                let pool = SqlitePoolOptions::new()
                    .connect_with(
                        SqliteConnectOptions::new()
                            .filename(path)
                            .create_if_missing(true),
                    )
                    .await
                    .unwrap();
                LocalRegistry::sqlite(pool, roots).await.unwrap()
            }
            Database::Postgres(postgres) => {
                let pool = PgPool::connect(&postgres.url).await.unwrap();
                LocalRegistry::postgres(pool, roots).await.unwrap()
            }
        }
    }

    fn path(&self, key: &str) -> &Path {
        &self.roots[key]
    }
}

async fn on_both_engines(scenario: impl AsyncFn(Fixture)) {
    let run = async |engine| scenario(Fixture::new(engine).await).await;
    tokio::join!(run(Engine::Sqlite), run(Engine::Postgres));
}

async fn expect_original(registry: &LocalRegistry, id: LocationId) {
    let dir = registry.open(id).await.unwrap();
    let mut bytes = Vec::new();
    regular_file(dir, SAMPLE.as_ref())
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    assert_eq!(bytes, BYTES);
}

fn marker(path: &Path) -> Uuid {
    Uuid::parse_str(&fs::read_to_string(path.join(MARKER)).unwrap()).unwrap()
}

#[tokio::test]
async fn the_saved_location_id_still_opens_the_original_root_after_rename_and_restart() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let registered = registry.register(ROOT, "  First name  ").await.unwrap();
        assert_eq!(registered.name, "First name");
        let path = fixture.path(ROOT);
        fs::write(path.join(SAMPLE), BYTES).unwrap();
        let original_marker = marker(path);
        assert_ne!(original_marker, Uuid::from(registered.id));

        let renamed = registry
            .rename(registered.id, registered.revision, "Second name")
            .await
            .unwrap();
        assert_eq!(renamed.id, registered.id);
        assert_ne!(renamed.revision, registered.revision);
        assert_eq!(renamed.name, "Second name");
        drop(registry);

        let restarted = fixture.connect().await;
        assert_eq!(restarted.location(registered.id).await.unwrap(), renamed);
        expect_original(&restarted, registered.id).await;
        assert_eq!(marker(path), original_marker);
    })
    .await;
}

#[tokio::test]
async fn an_absent_root_and_an_empty_replacement_are_not_initialized_on_reopen() {
    on_both_engines(async |fixture| {
        let id = fixture
            .connect()
            .await
            .register(ROOT, "Bound")
            .await
            .unwrap()
            .id;
        let path = fixture.path(ROOT);
        fs::write(path.join(SAMPLE), BYTES).unwrap();
        let moved = path.with_file_name("unmounted");
        fs::rename(path, &moved).unwrap();

        let registry = fixture.connect().await;
        assert!(matches!(
            registry.open(id).await,
            Err(RegistryError::Unavailable(error)) if error.kind() == io::ErrorKind::NotFound
        ));
        assert!(!path.exists());
        fs::create_dir(path).unwrap();
        assert!(matches!(
            registry.open(id).await,
            Err(RegistryError::WrongRoot(_))
        ));
        assert_eq!(path.read_dir().unwrap().count(), 0);
        assert!(matches!(
            registry.register(ROOT, "Replacement").await,
            Err(RegistryError::Conflict)
        ));
        assert_eq!(path.read_dir().unwrap().count(), 0);

        fs::remove_dir(path).unwrap();
        fs::rename(moved, path).unwrap();
        expect_original(&registry, id).await;
    })
    .await;
}

#[tokio::test]
async fn a_configuration_swap_does_not_make_another_registered_root_the_bound_destination() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let bound = registry.register(ROOT, "Bound").await.unwrap();
        let other = registry.register(OTHER, "Other").await.unwrap();
        let other_path = fixture.path(OTHER);
        let other_marker = marker(other_path);
        fs::write(fixture.path(ROOT).join(SAMPLE), BYTES).unwrap();

        let mut remapped = fixture.roots.clone();
        remapped.insert(ROOT.into(), other_path.to_owned());
        let restarted = fixture.connect_with(remapped).await;
        assert!(matches!(
            restarted.open(bound.id).await,
            Err(RegistryError::WrongRoot(_))
        ));
        assert_eq!(marker(other_path), other_marker);
        assert_eq!(restarted.location(other.id).await.unwrap(), other);

        let unconfigured = fixture.connect_with(BTreeMap::new()).await;
        assert!(matches!(
            unconfigured.open(bound.id).await,
            Err(RegistryError::Unavailable(error)) if error.kind() == io::ErrorKind::NotFound
        ));
        expect_original(&registry, bound.id).await;
    })
    .await;
}

#[tokio::test]
async fn competing_renames_of_the_same_revision_have_one_winner_and_keep_the_binding() {
    on_both_engines(async |fixture| {
        let first = fixture.connect().await;
        let second = fixture.connect().await;
        let original = first.register(ROOT, "Initial").await.unwrap();
        fs::write(fixture.path(ROOT).join(SAMPLE), BYTES).unwrap();
        let (left, right) = tokio::join!(
            first.rename(original.id, original.revision, "Left"),
            second.rename(original.id, original.revision, "Right")
        );
        let winner = only_winner(left, right, "Left", "Right");
        assert_eq!(winner.id, original.id);
        assert_ne!(winner.revision, original.revision);
        assert_eq!(second.location(original.id).await.unwrap(), winner);
        assert!(matches!(
            second.rename(original.id, original.revision, "Stale").await,
            Err(RegistryError::Conflict)
        ));
        expect_original(&second, original.id).await;
    })
    .await;
}

#[tokio::test]
async fn competing_registrations_for_one_root_key_cannot_initialize_the_losing_path() {
    on_both_engines(async |fixture| {
        let first = fixture.connect().await;
        let other = fixture.path(OTHER).to_owned();
        let second = fixture.connect_with([(ROOT.into(), other)].into()).await;
        let (left, right) =
            tokio::join!(first.register(ROOT, "Left"), second.register(ROOT, "Right"));
        let left_won = left.is_ok();
        let winner = only_winner(left, right, "Left", "Right");
        let (winner_key, loser_key, winning_registry, losing_registry) = if left_won {
            (ROOT, OTHER, first, second)
        } else {
            (OTHER, ROOT, second, first)
        };
        let path = fixture.path(winner_key);
        assert_eq!(path.read_dir().unwrap().count(), 1);
        assert_eq!(fixture.path(loser_key).read_dir().unwrap().count(), 0);
        assert_eq!(losing_registry.location(winner.id).await.unwrap(), winner);
        assert!(matches!(
            losing_registry.open(winner.id).await,
            Err(RegistryError::WrongRoot(_))
        ));
        fs::write(path.join(SAMPLE), BYTES).unwrap();
        expect_original(&winning_registry, winner.id).await;
    })
    .await;
}

fn only_winner(
    left: Result<Location, RegistryError>,
    right: Result<Location, RegistryError>,
    left_name: &str,
    right_name: &str,
) -> Location {
    let (winner, expected) = match (left, right) {
        (Ok(winner), Err(RegistryError::Conflict)) => (winner, left_name),
        (Err(RegistryError::Conflict), Ok(winner)) => (winner, right_name),
        other => panic!("expected one winner and one conflict, got {other:?}"),
    };
    assert_eq!(winner.name, expected);
    winner
}

#[tokio::test]
async fn a_conflicting_name_changes_neither_the_root_nor_the_saved_edit_revision() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let bound = registry.register(ROOT, "Étage").await.unwrap();
        assert!(matches!(
            registry.register(OTHER, "étage").await,
            Err(RegistryError::Conflict)
        ));
        assert_eq!(fixture.path(OTHER).read_dir().unwrap().count(), 0);

        let other = registry.register(OTHER, "Other").await.unwrap();
        assert!(matches!(
            registry.rename(other.id, other.revision, "étage").await,
            Err(RegistryError::Conflict)
        ));
        assert_eq!(registry.location(bound.id).await.unwrap(), bound);
        assert_eq!(registry.location(other.id).await.unwrap(), other);
    })
    .await;
}

#[tokio::test]
async fn failed_enrollment_leaves_the_name_and_root_key_available_but_does_not_adopt_a_marker() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let path = fixture.path(ROOT);
        let existing = Uuid::from_u128(7);
        fs::write(path.join(MARKER), existing.to_string()).unwrap();
        assert!(matches!(
            registry.register(ROOT, "Fresh").await,
            Err(RegistryError::Conflict)
        ));
        assert_eq!(marker(path), existing);

        fs::rename(path, path.with_file_name("never-adopted")).unwrap();
        assert!(matches!(
            registry.register(ROOT, "Fresh").await,
            Err(RegistryError::Unavailable(error)) if error.kind() == io::ErrorKind::NotFound
        ));
        assert!(!path.exists());
        fs::create_dir(path).unwrap();
        let fresh = registry.register(ROOT, "Fresh").await.unwrap();
        assert_ne!(marker(path), existing);
        assert_eq!(registry.location(fresh.id).await.unwrap(), fresh);
    })
    .await;
}

#[tokio::test]
async fn unknown_ids_and_invalid_labels_cannot_create_locations() {
    on_both_engines(async |fixture| {
        let registry = fixture.connect().await;
        let unknown = Uuid::nil().into();
        assert!(matches!(
            registry.open(unknown).await,
            Err(RegistryError::Missing)
        ));
        for name in [" ", "one\ntwo", &"x".repeat(81)] {
            assert!(matches!(
                registry.register(ROOT, name).await,
                Err(RegistryError::InvalidName)
            ));
        }
        assert_eq!(fixture.path(ROOT).read_dir().unwrap().count(), 0);
    })
    .await;
}
