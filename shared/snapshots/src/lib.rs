//! Owner-local implementation of the v1 database image port. Only the
//! registered owner supplies its pool, migrations and inventory query. The
//! coordinator receives a capability, never a database handle.
mod files;
mod store;

use std::path::PathBuf;
use std::sync::Arc;

use prism3d_contracts::snapshots_v1::*;
use prism3d_contracts::storage::objects_v1::{ObjectRef, OwnerId};
use tokio::sync::Mutex;
use uuid::Uuid;

pub use store::{Database, View};

/// An owner selects committed versions from the captured view, never a
/// second pool request. No inventory means the owner has no managed bytes.
pub type Inventory = Box<dyn for<'a> Fn(View<'a>) -> Operation<'a, Vec<ObjectRef>> + Send + Sync>;

/// Static owner declarations, not names supplied by the backup caller.
pub struct Schema {
    pub module: Module,
    pub tables: &'static [&'static str],
    pub sequences: &'static [&'static str],
    pub inventory: Option<Inventory>,
}

/// Trusted release configuration. Use an absolute, symlink-free path to
/// a private local directory outside every served and managed root. The
/// deployment must protect its ancestors from replacement during use.
pub struct Config {
    pub namespace: OwnerId,
    pub directory: PathBuf,
    pub requirements: Vec<ExternalRequirement>,
}

/// The release gives both halves to the coordinator alone. It must hold
/// deployment custody through each operation and fence release durably.
pub struct Participant {
    pub owner: RegisteredOwner,
    pub port: Arc<dyn SnapshotOwner>,
    pub issuer: ScopeIssuer<OwnerScope>,
}

impl Participant {
    #[must_use]
    pub fn grant(&self, key: SnapshotKey, action: OwnerAction) -> Grant<OwnerScope> {
        self.issuer.issue(OwnerScope {
            key,
            owner: self.owner.namespace,
            action,
        })
    }
}

impl Database {
    /// Bind a fresh verification audience. Staged bytes survive rebinding;
    /// process-local grants do not.
    #[must_use]
    pub fn participant(self, config: Config, schema: Schema) -> Participant {
        self.bind(config, schema, None)
    }

    /// Bind an owner that independently verifies its installation history.
    /// Even a correctly scoped grant cannot move a cut across histories.
    #[must_use]
    pub fn participant_in_history(
        self,
        config: Config,
        schema: Schema,
        history: History,
    ) -> Participant {
        self.bind(config, schema, Some(history))
    }

    fn bind(self, config: Config, schema: Schema, history: Option<History>) -> Participant {
        let (issuer, access) = bind_scope();
        let owner = RegisteredOwner {
            namespace: config.namespace,
            module: schema.module,
        };
        let port = Arc::new(Images {
            database: self,
            config,
            schema,
            owner,
            history,
            access,
            io: Arc::default(),
        });
        Participant {
            owner,
            issuer,
            port,
        }
    }
}

struct Images {
    database: Database,
    owner: RegisteredOwner,
    history: Option<History>,
    access: ScopeAccess<OwnerScope>,
    config: Config,
    schema: Schema,
    io: Arc<Mutex<()>>,
}

impl Images {
    fn admit(
        &self,
        grant: &Grant<OwnerScope>,
        key: SnapshotKey,
        action: OwnerAction,
    ) -> Result<(), SnapshotError> {
        self.access.authorize(
            grant,
            &OwnerScope {
                key,
                owner: self.owner.namespace,
                action,
            },
        )?;
        if let Some(history) = self.history {
            key.check_history(history)?;
        }
        Ok(())
    }
}

impl SnapshotOwner for Images {
    fn capture<'a>(
        &'a self,
        grant: &'a Grant<OwnerScope>,
        key: SnapshotKey,
    ) -> Operation<'a, OwnerCapture> {
        Box::pin(async move {
            self.admit(grant, key, OwnerAction::Capture)?;
            let files = self.files(key).await;
            let (format, schema_version, objects) =
                self.database.export(&self.schema, files.clone()).await?;
            let id = Uuid::new_v4();
            let content = files.seal(id).await?;
            let image = Image {
                id: id.into(),
                owner_version: OwnerVersion(1),
                schema_version,
                format,
                content,
            };
            Ok(OwnerCapture {
                key,
                image: OwnerImage {
                    owner: self.owner,
                    image,
                },
                objects,
                requirements: self.config.requirements.clone(),
            })
        })
    }

    fn open_image<'a>(
        &'a self,
        grant: &'a Grant<OwnerScope>,
        key: SnapshotKey,
        image: OwnerImage,
    ) -> Operation<'a, Box<dyn SnapshotBytes>> {
        Box::pin(async move {
            self.admit(grant, key, OwnerAction::Open(image))?;
            if image.owner != self.owner {
                return Err(SnapshotError::Missing);
            }
            self.files(key).await.open(image.image).await
        })
    }

    fn release<'a>(&'a self, grant: &'a Grant<OwnerScope>, key: SnapshotKey) -> Operation<'a, ()> {
        Box::pin(async move {
            self.admit(grant, key, OwnerAction::Release)?;
            self.files(key).await.release().await
        })
    }
}
