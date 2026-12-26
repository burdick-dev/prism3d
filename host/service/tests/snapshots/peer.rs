//! Test-only peers. The SQLite image and reference inventory come from
//! the same frozen selection. Rebinding preserves only staged data.
use std::io::{Cursor, Read};

use prism3d_host::snapshots::Participant;

use super::*;

pub(super) struct Saved {
    report: OwnerCapture,
    bytes: Vec<u8>,
}

struct Peer {
    owner: RegisteredOwner,
    access: ScopeAccess<OwnerScope>,
    state: Arc<State>,
}

pub(super) fn bind(n: u128, module: Module, state: Arc<State>) -> Participant {
    let (issuer, access) = bind_scope();
    let owner = RegisteredOwner {
        namespace: id(n).into(),
        module,
    };
    Participant {
        issuer,
        owner,
        port: Arc::new(Peer {
            owner,
            access,
            state,
        }),
    }
}

impl Peer {
    fn authorize(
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
        )
    }

    async fn selected(&self) -> Result<Vec<ObjectRef>, SnapshotError> {
        if self.owner.module != Module::Observations {
            return Ok(Vec::new());
        }
        let fault = *self.state.fault.lock().unwrap();
        match fault {
            Fault::Pause => {
                self.state.entered.notify_one();
                self.state.resume.notified().await;
            }
            Fault::Unavailable => return Err(SnapshotError::Unavailable),
            Fault::Export => return Err(SnapshotError::ExportFailed),
            Fault::MissingBytes => {
                return Ok(vec![ObjectRef {
                    object: id(404).into(),
                    content: digest(DATA),
                }]);
            }
            _ => (),
        }
        Ok(self
            .state
            .reference
            .lock()
            .unwrap()
            .iter()
            .copied()
            .collect())
    }
}

fn backup(objects: &[ObjectRef]) -> Vec<u8> {
    let source = rusqlite::Connection::open_in_memory().unwrap();
    source
        .execute(
            "create table archives (object text, size integer, digest blob)",
            [],
        )
        .unwrap();
    for object in objects {
        source
            .execute(
                "insert into archives values (?, ?, ?)",
                rusqlite::params![
                    Uuid::from(object.object).to_string(),
                    i64::try_from(object.content.bytes).unwrap(),
                    object.content.sha256
                ],
            )
            .unwrap();
    }
    let mut image = rusqlite::Connection::open_in_memory().unwrap();
    let result = rusqlite::backup::Backup::new(&source, &mut image)
        .unwrap()
        .step(-1)
        .unwrap();
    assert_eq!(result, rusqlite::backup::StepResult::Done);
    image.serialize("main").unwrap().to_vec()
}

impl SnapshotOwner for Peer {
    fn capture<'a>(
        &'a self,
        grant: &'a Grant<OwnerScope>,
        key: SnapshotKey,
    ) -> Operation<'a, OwnerCapture> {
        Box::pin(async move {
            self.authorize(grant, key, OwnerAction::Capture)?;
            let objects = self.selected().await?;
            let bytes = backup(&objects);
            let image = Image {
                id: Uuid::new_v4().into(),
                owner_version: OwnerVersion(1),
                schema_version: SchemaVersion(1),
                format: DatabaseFormat::SqliteOnlineBackup,
                content: digest(&bytes),
            };
            let mut report = OwnerCapture {
                key,
                image: OwnerImage {
                    owner: self.owner,
                    image,
                },
                objects,
                requirements: vec![],
            };
            if self.owner.module == Module::Observations {
                match *self.state.fault.lock().unwrap() {
                    Fault::WrongKey => report.key.id = id(234).into(),
                    Fault::WrongOwner => report.image.owner.namespace = id(1).into(),
                    _ => (),
                }
            }
            self.state.images.lock().unwrap().push(Saved {
                report: report.clone(),
                bytes,
            });
            Ok(report)
        })
    }

    fn open_image<'a>(
        &'a self,
        grant: &'a Grant<OwnerScope>,
        key: SnapshotKey,
        image: OwnerImage,
    ) -> Operation<'a, Box<dyn SnapshotBytes>> {
        Box::pin(async move {
            self.authorize(grant, key, OwnerAction::Open(image))?;
            let images = self.state.images.lock().unwrap();
            let saved = images
                .iter()
                .find(|s| s.report.key == key && s.report.image == image)
                .ok_or(SnapshotError::Missing)?;
            assert_eq!(digest(&saved.bytes), image.image.content);
            Ok(Box::new(Reader(Cursor::new(saved.bytes.clone()))) as Box<dyn SnapshotBytes>)
        })
    }

    fn release<'a>(&'a self, grant: &'a Grant<OwnerScope>, key: SnapshotKey) -> Operation<'a, ()> {
        Box::pin(async move {
            self.authorize(grant, key, OwnerAction::Release)?;
            self.state
                .images
                .lock()
                .unwrap()
                .retain(|s| s.report.key != key || s.report.image.owner != self.owner);
            if self.owner.module == Module::Observations
                && *self.state.fault.lock().unwrap() == Fault::Release
            {
                return Err(SnapshotError::Uncertain);
            }
            Ok(())
        })
    }
}

struct Reader(Cursor<Vec<u8>>);

impl SnapshotBytes for Reader {
    fn read<'a>(&'a mut self, buffer: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move { Ok(self.0.read(buffer).unwrap()) })
    }
}
