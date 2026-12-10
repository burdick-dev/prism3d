//! One task per printer owns its connection: it polls, records what it saw, and sleeps.
//! Controls are sent to that task, so only it ever talks to the printer.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use uuid::Uuid;

use super::camera;
use super::camera::Cameras;
use super::finish_photo::Finish;
use super::history::History;
use super::jobs::Jobs;
use super::pictures::Image;
use super::pictures::Pictures;
use super::plate_image::Fetched;
use super::protocol::Control;
use super::protocol::ControlError;
use super::protocol::Live;
use super::status::PrinterStatus;
use super::status::Readings;
use super::store;

#[derive(Clone)]
pub struct Sessions {
    tasks: Tasks,
    every: Duration,
    history: History,
    plate_images: Pictures,
    finish_photos: Pictures,
    cameras: Option<Cameras>,
    bambu_files: Option<u16>,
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
            history: History::new(unix_now()),
            plate_images: Pictures::default(),
            finish_photos: Pictures::default(),
            cameras: None,
            bambu_files: None,
        }
    }

    /// These sessions, taking finish photos through `cameras`. Without, they take none.
    #[must_use]
    pub fn seeing(self, cameras: Cameras) -> Self {
        Self {
            cameras: Some(cameras),
            ..self
        }
    }

    /// Sessions as `new` gives them, but reaching every Bambu printer's files on `port`, as a
    /// test's fake printer serves them.
    pub fn with_bambu_files_port(every: Duration, port: u16) -> Self {
        Self {
            bambu_files: Some(port),
            ..Self::new(every)
        }
    }

    /// Ends the session for one printer. A later `watch` starts a new one.
    pub fn stop(&self, id: Uuid) {
        if let Some(handle) = self.tasks.lock().expect("printer sessions").remove(&id) {
            handle.task.abort();
        }
        self.history.forget(id);
        self.plate_images.forget(id);
        self.finish_photos.forget(id);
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

    /// Asks a printer's session to send a control, and waits for the printer's answer.
    pub async fn send(&self, id: Uuid, control: Control) -> Result<(), SendError> {
        let commands = {
            let tasks = self.tasks.lock().expect("printer sessions");
            tasks.get(&id).map(|handle| handle.commands.clone())
        }
        .ok_or(SendError::NotWatched)?;
        let (reply, answer) = oneshot::channel();
        commands
            .send(Command { control, reply })
            .await
            .map_err(|_| SendError::NotWatched)?;
        answer
            .await
            .map_err(|_| SendError::NotWatched)?
            .map_err(SendError::Control)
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
        let (commands, inbox) = mpsc::channel(8);
        let mut live = printer.protocol.live();
        if let Some(port) = self.bambu_files {
            live.reach_bambu_files_on(port);
        }
        let session = Session {
            http,
            pool,
            id,
            live,
            printer,
            every: self.every,
            tasks: self.tasks.clone(),
            history: self.history.clone(),
            plate_images: self.plate_images.clone(),
            fetched: Fetched::default(),
            finish_photos: self.finish_photos.clone(),
            cameras: self.cameras.clone(),
            finish: Finish::default(),
        };
        let task = tokio::spawn(session.run(inbox, Jobs::new(id)));
        tasks.insert(id, Handle { task, commands });
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SendError {
    /// No session is running for that printer, because it is not saved or was removed.
    NotWatched,
    Control(ControlError),
}

struct Handle {
    task: JoinHandle<()>,
    commands: mpsc::Sender<Command>,
}

struct Command {
    control: Control,
    reply: oneshot::Sender<Result<(), ControlError>>,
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
    history: History,
    plate_images: Pictures,
    fetched: Fetched,
    finish_photos: Pictures,
    cameras: Option<Cameras>,
    finish: Finish,
}

impl Session {
    /// After a control is sent, the next poll runs at once so the card shows its effect. A poll
    /// that was saved also moves the printer's job along.
    async fn run(mut self, mut inbox: mpsc::Receiver<Command>, mut jobs: Jobs) {
        let mut reachable = true;
        loop {
            let update = self.poll().await;
            reachable = self.note_reachability(reachable, &update);
            self.keep(&update);
            let pending = match store::record(&self.pool, &self.printer, &update).await {
                // The printer was removed or pointed elsewhere while this poll ran, so this
                // session is done. A database error is not that.
                Ok(false) => return self.forget(),
                Ok(true) => {
                    self.track(&mut jobs, &update).await;
                    self.pictures(&update, &mut inbox).await
                }
                Err(error) => {
                    tracing::warn!(printer = %self.id, %error, "printer status was not saved");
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

    async fn track(&self, jobs: &mut Jobs, update: &PrinterStatus) {
        if let Err(error) = jobs.observe(&self.pool, update).await {
            tracing::warn!(printer = %self.id, %error, "printer job was not recorded");
        }
    }

    /// The job's pictures: its plate image, and in its last stretch, photos for its finish photo.
    async fn pictures(
        &mut self,
        update: &PrinterStatus,
        inbox: &mut mpsc::Receiver<Command>,
    ) -> Option<Command> {
        if let Some(command) = self.fetch_plate_image(update, inbox).await {
            return Some(command);
        }
        self.finish_photo(update, inbox).await
    }

    /// Keeps a finished job's newest photo as its finish photo, and in a print's last stretch,
    /// takes another every so often. A control sent meanwhile wins, as for the plate image.
    async fn finish_photo(
        &mut self,
        update: &PrinterStatus,
        inbox: &mut mpsc::Receiver<Command>,
    ) -> Option<Command> {
        if let Some((job, image)) = self.finish.settle(&self.finish_photos, self.id, update) {
            self.keep_picture(&self.finish_photos, job, image);
        }
        let job = self.finish.due(update, tokio::time::Instant::now())?;
        let cameras = self.cameras.clone()?;
        let url = camera::of_printer(&self.pool, &cameras, self.id)
            .await
            .ok()??;
        let jpeg = tokio::select! {
            jpeg = cameras.snapshot(&url) => jpeg.ok(),
            Some(command) = inbox.recv() => return Some(command),
        };
        if let Some(image) = jpeg.and_then(Image::photo) {
            self.finish.taken(job, image);
        }
        None
    }

    /// Fetches the plate image for each job, and drops it once the printer has no job. A control
    /// sent meanwhile wins: the fetch is dropped without counting as a try, the control is
    /// returned to be obeyed, and the next poll asks again.
    async fn fetch_plate_image(
        &mut self,
        update: &PrinterStatus,
        inbox: &mut mpsc::Receiver<Command>,
    ) -> Option<Command> {
        let job = self.fetched.wanted(&self.plate_images, self.id, update)?;
        let wait = self.live.plate_image_wait();
        let fetch = self
            .live
            .plate_image(&self.http, self.printer.target(), &job);
        let image = tokio::select! {
            image = tokio::time::timeout(wait, fetch) => image.ok().flatten(),
            Some(command) = inbox.recv() => {
                self.fetched.interrupted();
                return Some(command);
            }
        };
        if let Some(image) = image {
            self.fetched.done();
            self.keep_picture(&self.plate_images, job, image);
        }
        None
    }

    async fn obey(&mut self, command: Command) {
        let result = self
            .live
            .control(&self.http, self.printer.target(), command.control.clone())
            .await;
        if let Err(error) = result {
            tracing::warn!(printer = %self.id, control = ?command.control, ?error, "control failed");
        }
        let _ = command.reply.send(result);
    }

    async fn poll(&mut self) -> PrinterStatus {
        self.live
            .status(&self.http, self.printer.target())
            .await
            .unwrap_or_else(|()| PrinterStatus {
                state: "unavailable".to_string(),
                job_state: None,
                job_name: None,
                job_id: None,
                job_progress: None,
                print_duration: None,
                remaining_seconds: None,
                readings: Some(Readings::default()),
            })
    }

    /// Logs only the moment a printer stops or starts answering, not every failed poll.
    fn note_reachability(&self, was: bool, update: &PrinterStatus) -> bool {
        let now = update.state != "unavailable";
        match (was, now) {
            (false, true) => tracing::info!(printer = %self.id, "printer is answering again"),
            (true, false) => {
                tracing::warn!(printer = %self.id, address = %self.printer.address, "printer stopped answering");
            }
            _ => {}
        }
        now
    }

    /// Keeps the poll in the printer's history while this is still its session. Holding the
    /// sessions lock while noting means a printer removed or re-pointed meanwhile, whose history
    /// `stop` forgets after taking it out, cannot get the old session's reading back.
    fn keep(&self, update: &PrinterStatus) {
        let tasks = self.tasks.lock().expect("printer sessions");
        let current = tasks
            .get(&self.id)
            .is_some_and(|handle| handle.task.id() == tokio::task::id());
        if current {
            self.history.note(self.id, update, unix_now());
        }
    }

    /// Keeps a picture while this is still the printer's session, as `keep` does readings.
    fn keep_picture(&self, pictures: &Pictures, job: String, image: Image) {
        let tasks = self.tasks.lock().expect("printer sessions");
        let current = tasks
            .get(&self.id)
            .is_some_and(|handle| handle.task.id() == tokio::task::id());
        if current {
            pictures.keep(self.id, job, image);
        }
    }

    /// Removes this session's entry, unless a newer session for the printer already replaced it.
    fn forget(&self) {
        let mut tasks = self.tasks.lock().expect("printer sessions");
        let current = tasks
            .get(&self.id)
            .is_some_and(|handle| handle.task.id() == tokio::task::id());
        if current {
            tasks.remove(&self.id);
            self.history.forget(self.id);
            self.plate_images.forget(self.id);
            self.finish_photos.forget(self.id);
        }
    }
}

/// Seconds since the Unix epoch, by the wall clock.
pub(crate) fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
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
