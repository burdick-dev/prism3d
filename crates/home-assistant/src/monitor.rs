//! Periodic, short-lived checks for the currently saved credential.

use std::{sync::Arc, time::Duration};

use prism3d_contracts::host::source_bindings_v1::{SourceBindings, SourceBindingsGrant};
use serde::Serialize;
use sqlx::PgPool;
use sqlx::types::chrono::{DateTime, Utc};
use tokio::sync::{Mutex, MutexGuard, watch};
use tokio::task::JoinHandle;
use tokio::time::sleep;
use uuid::Uuid;

use super::{client, store};
use crate::place_sensors::{PlaceSensors, Places};

const CHECK_INTERVAL: Duration = Duration::from_secs(30);
const APP_CHECK_INTERVAL: Duration = Duration::from_secs(10);
const FIRST_RETRY: Duration = Duration::from_secs(5);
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
pub struct HomeAssistantMonitor {
    current: Arc<Mutex<Current>>,
    pub(crate) places: Places,
    pub(crate) power_bindings: Option<store::PowerBindings>,
}

impl HomeAssistantMonitor {
    /// Load the Host's connection in a release that does not install Filament.
    ///
    /// # Errors
    /// Returns a database error if the Host cannot load its saved settings.
    pub async fn start_without_filament(pool: &PgPool) -> sqlx::Result<Self> {
        Self::start_with_places(pool, Places::Absent).await
    }

    /// Load the Host's saved settings and publish place readings through the release's Filament port.
    ///
    /// # Errors
    /// Returns a database error if the Host cannot load its saved settings.
    pub async fn start_with_filament(
        pool: &PgPool,
        sensors: Arc<dyn PlaceSensors>,
        grant: SourceBindingsGrant,
    ) -> sqlx::Result<Self> {
        Self::start_with_places(
            pool,
            Places::Separate {
                sensors,
                grant: Arc::new(grant),
            },
        )
        .await
    }

    async fn start_with_places(pool: &PgPool, places: Places) -> sqlx::Result<Self> {
        let mut current = Current::new(pool, places.clone());
        if let Some(saved) = store::load(pool).await? {
            current.replace(saved.revision, saved.credentials, false);
        }
        Ok(Self {
            current: Arc::new(Mutex::new(current)),
            places,
            power_bindings: None,
        })
    }

    pub(crate) fn managed(pool: &PgPool, saved: store::SavedConnection, places: Places) -> Self {
        let mut current = Current::new(pool, places.clone());
        current.replace(saved.revision, saved.credentials, false);
        Self {
            current: Arc::new(Mutex::new(current)),
            places,
            power_bindings: None,
        }
    }

    /// Register the installed Machines owner before mounting manual settings.
    #[must_use]
    pub fn with_power_bindings(
        mut self,
        port: Arc<dyn SourceBindings>,
        grant: SourceBindingsGrant,
    ) -> Self {
        self.power_bindings = Some(store::PowerBindings {
            port,
            grant: Arc::new(grant),
        });
        self
    }

    /// Serialize updates to the stored revision and the in-memory task, never provider I/O.
    pub(super) async fn lock(&self) -> MutexGuard<'_, Current> {
        self.current.lock().await
    }
}

pub(super) struct Current {
    pool: PgPool,
    places: Places,
    active: Option<Active>,
    configuration: u64,
    latest_recheck: u64,
}

pub(super) struct Recheck(u64);

struct Active {
    revision: Uuid,
    status: watch::Receiver<Status>,
    task: JoinHandle<()>,
}

impl Drop for Active {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Current {
    fn new(pool: &PgPool, places: Places) -> Self {
        Self {
            pool: pool.clone(),
            places,
            active: None,
            configuration: 0,
            latest_recheck: 0,
        }
    }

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

    pub(super) fn begin_recheck(&mut self) -> Recheck {
        self.latest_recheck += 1;
        Recheck(self.latest_recheck)
    }

    pub(super) fn is_latest(&self, recheck: &Recheck) -> bool {
        self.latest_recheck == recheck.0
    }

    pub(super) fn apply_test_result(
        &mut self,
        saved: store::SavedConnection,
        result: Result<(), client::Error>,
    ) {
        match result {
            Ok(()) => {
                self.verified(saved.revision, saved.credentials);
            }
            Err(error) if !error.can_retry() => self.fail(saved.revision, error),
            // A transient manual failure is reported to the caller. Let periodic
            // checks continue to confirm an outage and manage retry timing.
            Err(_) => {}
        }
    }

    pub(super) fn verified(&mut self, revision: Uuid, credential: store::Connection) -> Status {
        self.replace(revision, credential, true)
    }

    fn replace(&mut self, revision: Uuid, credential: store::Connection, checked: bool) -> Status {
        let status = if checked {
            Status::connected()
        } else {
            Status::Checking
        };
        // Each run gets its own channel, even when re-testing the same revision. A
        // cancelled task can never write the current run's status.
        let (updates, receiver) = watch::channel(status.clone());
        self.active = None;
        let pool = self.pool.clone();
        let places = self.places.clone();
        self.active = Some(Active {
            revision,
            status: receiver,
            task: tokio::spawn(async move {
                if matches!(places, Places::Absent) {
                    run(credential, checked, updates).await;
                    return;
                }
                // Dropping the monitor cancels both loops together. A rejected
                // manual credential stops observation until the next test/save.
                tokio::select! {
                    () = run(credential.clone(), checked, updates) => crate::observations::invalidate(&pool, &places, revision).await,
                    () = crate::observations::run(pool.clone(), places.clone(), credential, revision) => (),
                }
            }),
        });
        status
    }

    fn fail(&mut self, revision: Uuid, error: client::Error) {
        let pool = self.pool.clone();
        let places = self.places.clone();
        self.active = Some(Active {
            revision,
            status: watch::channel(Status::not_connected(error)).1,
            task: tokio::spawn(async move {
                crate::observations::invalidate(&pool, &places, revision).await;
            }),
        });
    }

    pub(super) fn remove(&mut self) {
        self.configuration_changed();
        self.active = None;
    }
}

async fn run(credentials: store::Connection, checked: bool, updates: watch::Sender<Status>) {
    let managed = matches!(credentials.auth, store::Auth::Supervisor(_));
    let interval = if managed {
        APP_CHECK_INTERVAL
    } else {
        CHECK_INTERVAL
    };
    let mut first_failure = None;
    let mut delay = if checked { interval } else { Duration::ZERO };
    loop {
        sleep(delay).await;
        delay = match client::check(&credentials).await {
            Ok(()) => {
                updates.send_replace(Status::connected());
                first_failure = None;
                interval
            }
            Err(error) if error.can_retry() => {
                let now = Utc::now();
                if let Some(disconnected_at) = first_failure {
                    updates.send_replace(Status::Disconnected {
                        checked_at: now,
                        disconnected_at,
                        reason: error.reason(),
                    });
                    (delay * 2).min(MAX_RETRY)
                } else {
                    // Confirm a transient failure before replacing the last good status.
                    first_failure = Some(now);
                    FIRST_RETRY
                }
            }
            Err(error) => {
                updates.send_replace(Status::not_connected(error));
                if !managed {
                    return;
                }
                // The App cannot ask someone to edit the Supervisor credential.
                interval
            }
        };
    }
}
