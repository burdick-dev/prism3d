//! One task per printer owns its connection: it polls, records what it saw, and sleeps.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use tokio::task::JoinHandle;
use uuid::Uuid;

use super::protocol::Protocol;
use super::status::PrinterStatus;
use super::status::Readings;
use super::store;

#[derive(Clone)]
pub struct Sessions {
    tasks: Tasks,
    every: Duration,
}

impl Default for Sessions {
    fn default() -> Self {
        Self::new(Duration::from_secs(2))
    }
}

impl Sessions {
    pub fn new(every: Duration) -> Self {
        Self {
            tasks: Arc::new(std::sync::Mutex::new(HashMap::new())),
            every,
        }
    }

    /// Ends the session for one printer. A later `watch` starts a new one.
    pub fn stop(&self, id: Uuid) {
        if let Some(handle) = self.tasks.lock().expect("printer sessions").remove(&id) {
            handle.abort();
        }
    }

    pub fn is_watching(&self, id: Uuid) -> bool {
        self.tasks
            .lock()
            .expect("printer sessions")
            .contains_key(&id)
    }

    /// Starts the session for one printer, unless it already has one.
    pub(crate) fn watch(&self, http: reqwest::Client, pool: PgPool, printer: store::Connection) {
        let id = printer.id;
        let mut tasks = self.tasks.lock().expect("printer sessions");
        if tasks.contains_key(&id) {
            return;
        }
        let session = Session {
            http,
            pool,
            id,
            protocol: printer.protocol,
            address: printer.address,
            token: printer.token,
            every: self.every,
            tasks: self.tasks.clone(),
        };
        let handle = tokio::spawn(session.run());
        tasks.insert(id, handle);
    }
}

type Tasks = Arc<std::sync::Mutex<HashMap<Uuid, JoinHandle<()>>>>;

/// One printer's connection: poll, record, sleep, until the printer row is gone.
struct Session {
    http: reqwest::Client,
    pool: PgPool,
    id: Uuid,
    protocol: Protocol,
    address: String,
    token: Option<String>,
    every: Duration,
    tasks: Tasks,
}

impl Session {
    async fn run(self) {
        let mut reachable = true;
        loop {
            let update = self.poll().await;
            reachable = self.note_reachability(reachable, &update);
            match store::record(&self.pool, self.id, &update).await {
                // The printer was removed while this poll ran. A database error is not that.
                Ok(false) => return self.forget(),
                Ok(true) => {}
                Err(error) => {
                    tracing::warn!(printer = %self.id, %error, "printer status was not saved");
                }
            }
            tokio::time::sleep(self.every).await;
        }
    }

    async fn poll(&self) -> PrinterStatus {
        self.protocol
            .status(&self.http, &self.address, self.token.as_deref())
            .await
            .unwrap_or_else(|()| PrinterStatus {
                state: "unavailable".to_string(),
                job_state: None,
                job_name: None,
                job_progress: None,
                print_duration: None,
                readings: Some(Readings::default()),
            })
    }

    /// Logs only the moment a printer stops or starts answering, not every failed poll.
    fn note_reachability(&self, was: bool, update: &PrinterStatus) -> bool {
        let now = update.state != "unavailable";
        match (was, now) {
            (false, true) => tracing::info!(printer = %self.id, "printer is answering again"),
            (true, false) => {
                tracing::warn!(printer = %self.id, address = %self.address, "printer stopped answering");
            }
            _ => {}
        }
        now
    }

    /// Removes this session's entry, unless a newer session for the printer already replaced it.
    fn forget(&self) {
        let mut tasks = self.tasks.lock().expect("printer sessions");
        let current = tasks
            .get(&self.id)
            .is_some_and(|handle| handle.id() == tokio::task::id());
        if current {
            tasks.remove(&self.id);
        }
    }
}

/// Starts a session for every saved printer. Called once at startup.
pub async fn resume(
    pool: &PgPool,
    http: &reqwest::Client,
    sessions: &Sessions,
) -> Result<(), sqlx::Error> {
    for printer in store::connections(pool).await? {
        sessions.watch(http.clone(), pool.clone(), printer);
    }
    Ok(())
}
