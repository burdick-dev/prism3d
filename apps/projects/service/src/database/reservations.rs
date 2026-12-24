//! SQLite equivalents of the location and publication locks that survive I/O.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};
use uuid::Uuid;

use super::Pool;

#[derive(Debug, Default)]
pub(super) struct Reservations {
    locations: Mutex<HashMap<Uuid, usize>>,
    publications: Mutex<HashMap<Publication, Weak<AsyncMutex<()>>>>,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum Publication {
    WorkingDirectory(Uuid),
    Artifact { profile: Uuid, upload: Uuid },
}

pub(super) struct LocationPin {
    id: Uuid,
    reservations: Arc<Reservations>,
}

impl Reservations {
    pub(super) fn pin(self: &Arc<Self>, id: Uuid) -> LocationPin {
        let mut locations = self
            .locations
            .lock()
            .expect("no I/O while pinning a location");
        *locations.entry(id).or_default() += 1;
        LocationPin {
            id,
            reservations: self.clone(),
        }
    }

    pub(super) fn pinned(&self, id: Uuid) -> bool {
        self.locations
            .lock()
            .expect("no I/O while pinning a location")
            .contains_key(&id)
    }

    fn publication(&self, key: Publication) -> Arc<AsyncMutex<()>> {
        let mut publishers = self
            .publications
            .lock()
            .expect("no I/O while booking a publisher");
        if let Some(mutex) = publishers.get(&key).and_then(Weak::upgrade) {
            return mutex;
        }
        publishers.retain(|_, mutex| mutex.strong_count() > 0);
        let mutex = Arc::new(AsyncMutex::default());
        publishers.insert(key, Arc::downgrade(&mutex));
        mutex
    }
}

impl Drop for LocationPin {
    fn drop(&mut self) {
        let mut locations = self
            .reservations
            .locations
            .lock()
            .expect("no I/O while pinning a location");
        if let std::collections::hash_map::Entry::Occupied(mut entry) = locations.entry(self.id) {
            if *entry.get() == 1 {
                entry.remove();
            } else {
                *entry.get_mut() -= 1;
            }
        }
    }
}

impl Pool {
    /// Serialize only publishers of the same project, before acquiring the SQL writer.
    /// PostgreSQL keeps its transaction advisory lock.
    pub(crate) async fn publisher(&self, id: Uuid) -> Option<OwnedMutexGuard<()>> {
        self.publication(Publication::WorkingDirectory(id)).await
    }

    /// Like the PostgreSQL receipt insert, hold off a competing upload until
    /// this exact profile's receipt has committed or failed.
    pub(crate) async fn artifact_upload(
        &self,
        profile: Uuid,
        upload: Uuid,
    ) -> Option<OwnedMutexGuard<()>> {
        self.publication(Publication::Artifact { profile, upload })
            .await
    }

    async fn publication(&self, key: Publication) -> Option<OwnedMutexGuard<()>> {
        match self {
            Self::Postgres(_) => None,
            Self::Sqlite(owner) => Some(owner.reservations.publication(key).lock_owned().await),
        }
    }
}
