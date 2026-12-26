//! Test-only Observations inventory until #613 and #620. Storage publication
//! and the SQLite snapshot are real, with separate authorities.
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use prism3d_contracts::snapshots_v1::{ManagedVersion, Module, ObjectPin};
use prism3d_contracts::storage::objects_v1::{self as objects, Content, ObjectRef, bind_owner};
use prism3d_host::snapshots::{HostImage, Participant};
use prism3d_snapshots::{Database, Schema};
use prism3d_storage::registry::LocalRegistry;
use sea_query::Query;
use sqlx::{SqlitePool, migrate::Migrator, sqlite::SqliteConnectOptions};
use tokio::sync::Notify;
use uuid::Uuid;

pub(super) const ARCHIVE: &[u8] = b"observation block";
static MIGRATIONS: Migrator = sqlx::migrate!("./tests/installation_snapshots/fixtures");

pub(super) struct Archive {
    pub(super) pin: ObjectPin,
    pub(super) entered: Notify,
    pub(super) resume: Notify,
    pool: SqlitePool,
}

impl Archive {
    pub(super) async fn publish(storage: &LocalRegistry, root: &Path) -> Self {
        let owner = Uuid::from_u128(3).into();
        let location = storage.register("primary", "Archives").await.unwrap().id;
        let (grant, access) = bind_owner(owner);
        let port = storage.objects(access);
        let request = objects::WriteRequest {
            id: Uuid::from_u128(41).into(),
            location,
            content: crate::content(ARCHIVE),
        };
        port.reserve(&grant, request).await.unwrap();
        port.stage(&grant, request.id, &mut Block(ARCHIVE))
            .await
            .unwrap();
        port.verify(&grant, request.id).await.unwrap();
        let reference = port.publish(&grant, request.id).await.unwrap();

        let options = SqliteConnectOptions::new()
            .filename(root.join("observations.sqlite"))
            .create_if_missing(true);
        let pool = SqlitePool::connect_with(options).await.unwrap();
        MIGRATIONS.run(&pool).await.unwrap();
        sqlx::query("insert into archives values (?, ?, ?)")
            .bind(Uuid::from(reference.object))
            .bind(i64::try_from(reference.content.bytes).unwrap())
            .bind(reference.content.sha256.to_vec())
            .execute(&pool)
            .await
            .unwrap();
        Self {
            pin: ObjectPin {
                version: ManagedVersion { owner, reference },
                location,
            },
            entered: Notify::new(),
            resume: Notify::new(),
            pool,
        }
    }

    pub(super) fn participant(self: &Arc<Self>, config: HostImage) -> Participant {
        let archive = self.clone();
        let schema = Schema {
            module: Module::Observations,
            tables: &["_sqlx_migrations", "archives"],
            sequences: &[],
            inventory: Some(Box::new(move |mut view| {
                let archive = archive.clone();
                Box::pin(async move {
                    // Queue writes between owner captures, while this view is held.
                    archive.entered.notify_one();
                    archive.resume.notified().await;
                    let query = Query::select()
                        .columns(["object", "size", "digest"])
                        .from("archives")
                        .take();
                    let rows: Vec<(Uuid, i64, Vec<u8>)> = view.all(query).await?;
                    Ok(rows.into_iter().map(reference).collect())
                })
            })),
        };
        Database::sqlite(&self.pool, &MIGRATIONS).participant(config, schema)
    }

    pub(super) async fn unlink(&self, storage: &LocalRegistry) {
        let deleted = sqlx::query("delete from archives")
            .execute(&self.pool)
            .await
            .unwrap();
        assert_eq!(deleted.rows_affected(), 1);
        let (grant, access) = bind_owner(self.pin.version.owner);
        let port = storage.objects(access);
        let reference = self.pin.version.reference;
        let release = objects::ReleaseRequest {
            id: Uuid::from_u128(42).into(),
            reference,
        };
        port.release(&grant, release).await.unwrap();
        let range = objects::ByteRange {
            offset: 0,
            length: reference.content.bytes,
        };
        assert_eq!(
            port.open_range(&grant, reference, range).await.err(),
            Some(objects::StorageError::Missing)
        );
    }
}

fn reference((id, size, digest): (Uuid, i64, Vec<u8>)) -> ObjectRef {
    ObjectRef {
        object: id.into(),
        content: Content {
            bytes: u64::try_from(size).unwrap(),
            sha256: digest.try_into().unwrap(),
        },
    }
}

struct Block(&'static [u8]);

impl objects::ByteStream for Block {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> objects::Operation<'a, usize> {
        Box::pin(async move { Ok(self.0.read(buffer).unwrap()) })
    }
}
