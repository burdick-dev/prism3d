//! The server's one heartbeat task for the currently saved credential.

use std::{sync::Arc, time::Duration};

use serde::Serialize;
use sqlx::PgPool;
use sqlx::types::chrono::{DateTime, Utc};
use tokio::sync::{Mutex, MutexGuard, watch};
use tokio::task::JoinHandle;
use tokio::time::sleep;
use uuid::Uuid;

use super::{client, store};

const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(30);
const FIRST_RETRY: Duration = Duration::from_secs(1);
const MAX_RETRY: Duration = Duration::from_secs(60);

#[derive(Clone, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(super) enum Status {
    Checking,
    Connected {
        checked_at: DateTime<Utc>,
    },
    NotConnected {
        checked_at: DateTime<Utc>,
        reason: &'static str,
    },
    Disconnected {
        checked_at: DateTime<Utc>,
        disconnected_at: DateTime<Utc>,
        reason: &'static str,
    },
}

impl Status {
    fn connected() -> Self {
        Self::Connected {
            checked_at: Utc::now(),
        }
    }

    fn not_connected(error: client::Error) -> Self {
        Self::NotConnected {
            checked_at: Utc::now(),
            reason: error.reason(),
        }
    }
}

#[derive(Clone)]
pub struct HomeAssistantMonitor(Arc<Mutex<Current>>);

impl HomeAssistantMonitor {
    /// Load saved settings at startup; the provider handshake runs in the background.
    pub async fn start(pool: &PgPool) -> sqlx::Result<Self> {
        let mut current = Current::default();
        if let Some(saved) = store::load(pool).await? {
            current.replace(saved.revision, saved.credentials, None);
        }
        Ok(Self(Arc::new(Mutex::new(current))))
    }

    /// Serialize updates to the stored revision and the in-memory task, never provider I/O.
    pub(super) async fn lock(&self) -> MutexGuard<'_, Current> {
        self.0.lock().await
    }
}

#[derive(Default)]
pub(super) struct Current {
    active: Option<Active>,
    configuration: u64,
    latest_recheck: u64,
}

pub(super) struct Recheck {
    order: u64,
    was_disconnected: bool,
}

impl Recheck {
    pub(super) fn keep_retrying(&self, error: client::Error) -> bool {
        self.was_disconnected && error.can_retry()
    }
}

struct Active {
    revision: Uuid,
    status: watch::Receiver<Status>,
    task: Option<JoinHandle<()>>,
}

impl Drop for Active {
    fn drop(&mut self) {
        if let Some(task) = &self.task {
            task.abort();
        }
    }
}

impl Current {
    pub(super) fn status(&self, revision: Uuid) -> Option<Status> {
        let active = self.active.as_ref()?;
        (active.revision == revision).then(|| active.status.borrow().clone())
    }

    pub(super) fn generation(&self) -> u64 {
        self.configuration
    }

    pub(super) fn configuration_changed(&mut self) {
        // The DB revision protects an existing row. This generation also protects
        // an empty snapshot across a save and subsequent removal.
        self.configuration += 1;
    }

    pub(super) fn begin_recheck(&mut self, revision: Uuid) -> Recheck {
        self.latest_recheck += 1;
        Recheck {
            order: self.latest_recheck,
            was_disconnected: matches!(self.status(revision), Some(Status::Disconnected { .. })),
        }
    }

    pub(super) fn is_latest(&self, recheck: &Recheck) -> bool {
        self.latest_recheck == recheck.order
    }

    pub(super) fn replace(
        &mut self,
        revision: Uuid,
        credential: store::Connection,
        checked: Option<client::Heartbeat>,
    ) -> Status {
        let status = if checked.is_some() {
            Status::connected()
        } else {
            Status::Checking
        };
        // Each run gets its own channel, even when re-testing the same revision. A
        // cancelled task can never write the current run's status.
        let (updates, receiver) = watch::channel(status.clone());
        self.active = None;
        self.active = Some(Active {
            revision,
            status: receiver,
            task: Some(tokio::spawn(run(credential, checked, updates))),
        });
        status
    }

    pub(super) fn fail(&mut self, revision: Uuid, error: client::Error) {
        self.active = Some(Active {
            revision,
            status: watch::channel(Status::not_connected(error)).1,
            task: None,
        });
    }

    pub(super) fn remove(&mut self) {
        self.configuration_changed();
        self.active = None;
    }
}

async fn run(
    credentials: store::Connection,
    mut checked: Option<client::Heartbeat>,
    updates: watch::Sender<Status>,
) {
    let mut outage_start = None;
    let mut delay = FIRST_RETRY;
    loop {
        let result = match checked.take() {
            Some(socket) => Ok(socket),
            None => client::check(&credentials).await.inspect(|_| {
                updates.send_replace(Status::connected());
            }),
        };
        let error = match result {
            Ok(socket) => {
                outage_start = None;
                delay = FIRST_RETRY;
                follow(socket, &updates).await
            }
            Err(error) => error,
        };
        if !error.can_retry() {
            updates.send_replace(Status::not_connected(error));
            return;
        }
        let now = Utc::now();
        updates.send_replace(Status::Disconnected {
            checked_at: now,
            disconnected_at: *outage_start.get_or_insert(now),
            reason: error.reason(),
        });
        sleep(delay).await;
        delay = (delay * 2).min(MAX_RETRY);
    }
}

async fn follow(mut socket: client::Heartbeat, updates: &watch::Sender<Status>) -> client::Error {
    loop {
        if let Err(error) = socket.next(HEARTBEAT_INTERVAL).await {
            return error;
        }
        updates.send_replace(Status::connected());
    }
}
