//! A session's pictures: the finish photo of a job, and the plate image fetched for it.

use tokio::sync::mpsc;

use super::Command;
use super::Session;
use crate::printers::finish_photo::Candidate;
use crate::printers::pictures::Image;
use crate::printers::pictures::Pictures;
use crate::printers::status::PrinterStatus;

impl Session {
    /// Settles the finish photos for this poll, and in a print's last stretch, starts a photo on
    /// a task of its own. Gives back a finished job's photo, kept once the poll is saved.
    pub(super) fn settle_photos(&mut self, update: &PrinterStatus) -> Option<(String, Candidate)> {
        let camera = self.cameras.as_ref().map(|cameras| (&self.pool, cameras));
        self.finish
            .after_poll(&self.finish_photos, self.id, update, camera)
    }

    /// Fetches the plate image for each job, and drops it once the printer has no job. A control
    /// sent meanwhile wins: the fetch is dropped without counting as a try, the control is
    /// returned to be obeyed, and the next poll asks again.
    pub(super) async fn fetch_plate_image(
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

    /// Keeps a picture while this is still the printer's session, as `keep` does readings.
    pub(super) fn keep_picture(&self, pictures: &Pictures, job: String, image: Image) {
        let tasks = self.tasks.lock().expect("printer sessions");
        if Self::is_current(&tasks, self.id) {
            pictures.keep(self.id, job, image);
        }
    }
}
