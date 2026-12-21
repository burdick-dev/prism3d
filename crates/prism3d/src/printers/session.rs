//! One task per printer owns its connection: it polls, records what it saw, and sleeps.
//! Controls are sent to that task, so only it ever talks to the printer.

mod commands;
mod observation;
mod pictures;
mod recovery;
mod webcams;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use uuid::Uuid;

use super::camera::Cameras;
use super::drying::Drying;
use super::errors;
use super::finish_photo::{self, Finish};
use super::history::{self, History, unix_now};
use super::jobs::Jobs;
use super::pictures::{Image, Pictures};
use super::plate_image::Fetched;
use super::positions::Positions;
use super::protocol::{Live, StatusError};
use super::status::PrinterStatus;
use super::store;
use crate::BambuTrust;
use commands::Command;
pub use commands::SendError;

#[derive(Clone)]
pub struct Sessions {
    tasks: Tasks,
    configuration: Arc<tokio::sync::Mutex<()>>,
    every: Duration,
    history: History,
    plate_images: Pictures,
    finish_photos: Pictures,
    cameras: Option<Cameras>,
    photo_every: Duration,
    bambu_trust: BambuTrust,
    bambu_files: Option<u16>,
    recovery: recovery::Memory,
    /// Where a printer whose plate image or finish photo changed is announced.
    nudges: broadcast::Sender<Uuid>,
}

impl Default for Sessions {
    fn default() -> Self {
        Self::new(Duration::from_secs(2))
    }
}

impl Sessions {
    pub fn new(every: Duration) -> Self {
        let nudges = broadcast::channel(64).0;
        Self {
            tasks: Arc::new(std::sync::Mutex::new(HashMap::new())),
            configuration: Arc::default(),
            every,
            history: History::default(),
            plate_images: Pictures::announcing(nudges.clone()),
            finish_photos: Pictures::announcing(nudges.clone()),
            cameras: None,
            photo_every: finish_photo::EVERY,
            bambu_trust: BambuTrust::default(),
            bambu_files: None,
            recovery: recovery::Memory::default(),
            nudges,
        }
    }

    /// Serialize binding changes and session replacement with Bambu observations and publishing.
    /// No caller holds this while waiting for a status report over the network.
    pub(crate) fn configuration(&self) -> &tokio::sync::Mutex<()> {
        &self.configuration
    }

    /// The printers whose plate image or finish photo changes, as they change.
    pub(crate) fn nudges(&self) -> broadcast::Receiver<Uuid> {
        self.nudges.subscribe()
    }

    /// These sessions, taking finish photos through `cameras`. Without, they take none.
    #[must_use]
    pub fn seeing(self, cameras: Cameras) -> Self {
        Self {
            cameras: Some(cameras),
            ..self
        }
    }

    /// These sessions, taking a finish photo every `every` in a print's last stretch rather than
    /// every 15 seconds, as a test does.
    #[must_use]
    pub fn photographing_every(self, every: Duration) -> Self {
        Self {
            photo_every: every,
            ..self
        }
    }

    /// Use this Bambu trust for setup checks and the sessions started by this registry.
    #[must_use]
    pub fn trusting_bambu(self, trust: BambuTrust) -> Self {
        Self {
            bambu_trust: trust,
            ..self
        }
    }

    pub(super) fn bambu_trust(&self) -> &BambuTrust {
        &self.bambu_trust
    }

    /// Sessions as `new` gives them, but reaching every Bambu printer's files on `port`, as a
    /// test's fake printer serves them.
    pub fn with_bambu_files_port(every: Duration, port: u16) -> Self {
        Self {
            bambu_files: Some(port),
            ..Self::new(every)
        }
    }

    /// Ends the session for one printer, and forgets what it read and photographed. A later
    /// `watch` starts a new one.
    pub fn stop(&self, id: Uuid) {
        self.end(id);
        self.recovery.forget(id);
        self.forget_readings(id);
    }

    fn forget_readings(&self, id: Uuid) {
        self.history.forget(id);
        self.plate_images.forget(id);
        self.finish_photos.forget(id);
    }

    /// Restarts a binding. A reconnect may change the machine, so its readings cannot carry over.
    pub(crate) fn restart(
        &self,
        http: reqwest::Client,
        pool: PgPool,
        printer: store::Connection,
        reconnect: bool,
    ) {
        self.end(printer.id);
        if reconnect {
            self.forget_readings(printer.id);
        }
        self.watch(http, pool, printer, None);
    }

    fn end(&self, id: Uuid) {
        if let Some(handle) = self.tasks.lock().expect("printer sessions").remove(&id) {
            handle.task.abort();
        }
    }

    /// What each printer's session has read recently.
    pub(crate) fn history(&self) -> &History {
        &self.history
    }

    /// Each printer's current plate image.
    pub(crate) fn plate_images(&self) -> &Pictures {
        &self.plate_images
    }

    /// Each printer's finish photo of its last job, while the card still shows that job.
    pub(crate) fn finish_photos(&self) -> &Pictures {
        &self.finish_photos
    }

    pub fn is_watching(&self, id: Uuid) -> bool {
        self.tasks
            .lock()
            .expect("printer sessions")
            .contains_key(&id)
    }

    /// Starts the session for one printer, unless it already has one.
    pub(crate) fn watch(
        &self,
        http: reqwest::Client,
        pool: PgPool,
        printer: store::Connection,
        verified: Option<[u8; 32]>,
    ) {
        let id = printer.id;
        let mut tasks = self.tasks.lock().expect("printer sessions");
        if tasks.contains_key(&id) {
            return;
        }
        let (commands, inbox) = mpsc::channel(8);
        let mut live = printer.protocol.live(self.bambu_trust.clone());
        if let Live::PrusaLink(link) = &mut live {
            // Only a just-completed setup can seed identity. Never restore it from storage.
            link.hardware = verified;
        }
        live.record_bambu_mode_with(self.mode_recorder(&pool, &printer));
        if let Some(port) = self.bambu_files {
            live.reach_bambu_files_on(port);
        }
        if let Live::Bambu(bambu) = &mut live
            && let Some(attempt) = self.recovery.for_binding(&printer)
        {
            bambu.continue_recovery(attempt);
        }
        let session = Session {
            http,
            pool,
            id,
            live,
            printer,
            every: self.every,
            tasks: self.tasks.clone(),
            configuration: self.configuration.clone(),
            history: self.history.clone(),
            plate_images: self.plate_images.clone(),
            fetched: Fetched::default(),
            finish_photos: self.finish_photos.clone(),
            cameras: self.cameras.clone(),
            finish: Finish::new(self.photo_every),
            positions: Positions::default(),
            drying: Drying::default(),
            recovery: self.recovery.clone(),
        };
        let task = tokio::spawn(session.run(inbox, Jobs::new(id)));
        tasks.insert(id, Handle { task, commands });
    }
}

struct Handle {
    task: JoinHandle<()>,
    commands: mpsc::Sender<Command>,
}

type Tasks = Arc<std::sync::Mutex<HashMap<Uuid, Handle>>>;

/// One printer's connection: poll, record, sleep, until the printer row is gone.
struct Session {
    http: reqwest::Client,
    pool: PgPool,
    id: Uuid,
    printer: store::Connection,
    live: Live,
    every: Duration,
    tasks: Tasks,
    configuration: Arc<tokio::sync::Mutex<()>>,
    history: History,
    plate_images: Pictures,
    fetched: Fetched,
    finish_photos: Pictures,
    cameras: Option<Cameras>,
    finish: Finish,
    positions: Positions,
    drying: Drying,
    recovery: recovery::Memory,
}

impl Session {
    /// After a control is sent, the next poll runs at once so the card shows its effect. A poll
    /// that was saved also moves the printer's job along.
    async fn run(mut self, mut inbox: mpsc::Receiver<Command>, mut jobs: Jobs) {
        let mut previous_failure = None;
        let mut webcams = webcams::Refresh::default();
        loop {
            let polled = self.poll(&mut webcams).await;
            let failure = polled.as_ref().err().copied();
            self.note_reachability(previous_failure, failure);
            previous_failure = failure;
            let update = polled.unwrap_or_else(|_| PrinterStatus::unavailable());
            // A finish photo another job no longer owns is gone before this poll is shown.
            let finished = self.settle_photos(&update);
            self.keep(&update).await;
            let pending = match store::record(&self.pool, &self.printer, &update).await {
                // The printer was removed or pointed elsewhere while this poll ran, so this
                // session is done. A database error is not that.
                Ok(false) => return self.forget(),
                Ok(true) => self.saved(&mut jobs, &update, finished, &mut inbox).await,
                Err(error) => {
                    tracing::warn!(printer = %self.id, %error, "printer status was not saved");
                    self.finish.unsaved(finished.map(|(_, image)| image));
                    None
                }
            };
            // A control that arrived mid-fetch is obeyed at once, and polled for at once.
            if let Some(command) = pending {
                self.obey(command).await;
                continue;
            }
            tokio::select! {
                () = tokio::time::sleep(self.every) => {}
                Some(command) = inbox.recv() => self.obey(command).await,
            }
        }
    }

    /// After a poll is saved: the job moves along, what the printer holds and dries is recorded, a
    /// finished job's photo is kept, and the plate image is fetched. Gives back a control that
    /// arrived mid-fetch.
    async fn saved(
        &mut self,
        jobs: &mut Jobs,
        update: &PrinterStatus,
        finished: Option<(String, Image)>,
        inbox: &mut mpsc::Receiver<Command>,
    ) -> Option<Command> {
        self.track(jobs, update).await;
        self.positions.after_poll(&self.pool, self.id, update).await;
        self.drying.after_poll(&self.pool, self.id, update).await;
        if let Some((job, image)) = finished {
            self.keep_picture(&self.finish_photos, job, image);
        }
        self.fetch_plate_image(update, inbox).await
    }

    async fn track(&self, jobs: &mut Jobs, update: &PrinterStatus) {
        if let Err(error) = jobs.observe(&self.pool, update).await {
            tracing::warn!(printer = %self.id, %error, "printer job was not recorded");
        }
    }

    async fn poll(&mut self, webcams: &mut webcams::Refresh) -> Result<PrinterStatus, StatusError> {
        let model = self.printer.model;
        let result = self
            .live
            .status(&self.http, self.printer.target(), model)
            .await;
        webcams
            .check(&self.pool, &self.printer, result.is_ok())
            .await;
        result.map(|status| errors::with_door(status, model.door_sensor))
    }

    /// Logs when the connection recovers or the reason it cannot be used changes.
    fn note_reachability(&self, was: Option<StatusError>, now: Option<StatusError>) {
        if was == now {
            return;
        }
        let Some(failure) = now else {
            tracing::info!(printer = %self.id, "printer is answering again");
            return;
        };
        let reason = match failure {
            StatusError::BambuCertificate => "Bambu MQTT certificate could not be verified",
            StatusError::Unreachable => "printer stopped answering",
        };
        tracing::warn!(printer = %self.id, address = %self.printer.address, "{reason}");
    }

    /// Keeps a sample of this poll when one is due, while this is still the printer's session. The
    /// lock held while noting keeps a removed or re-pointed printer from getting this job back.
    async fn keep(&self, update: &PrinterStatus) {
        let sample = {
            let tasks = self.tasks.lock().expect("printer sessions");
            Self::is_current(&tasks, self.id)
                .then(|| self.history.note(self.id, update, unix_now()))
        };
        history::keep(&self.pool, &self.printer, sample.flatten()).await;
    }

    /// Whether this task is still the one registered for its printer.
    fn is_current(tasks: &HashMap<Uuid, Handle>, id: Uuid) -> bool {
        tasks
            .get(&id)
            .is_some_and(|handle| handle.task.id() == tokio::task::id())
    }

    /// Removes this session's entry, unless a newer session for the printer already replaced it.
    fn forget(&self) {
        let mut tasks = self.tasks.lock().expect("printer sessions");
        if Self::is_current(&tasks, self.id) {
            tasks.remove(&self.id);
            self.history.forget(self.id);
            self.plate_images.forget(self.id);
            self.finish_photos.forget(self.id);
        }
    }
}

/// Starts a session for every saved printer. Called once at startup.
pub async fn resume(
    pool: &PgPool,
    http: &reqwest::Client,
    sessions: &Sessions,
) -> Result<(), sqlx::Error> {
    store::reset_modes(pool).await?;
    store::reset_webcams(pool).await?;
    for printer in store::connections(pool).await? {
        sessions.watch(http.clone(), pool.clone(), printer, None);
    }
    Ok(())
}
