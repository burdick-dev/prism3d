//! One transfer at a time per printer. Keep serving controls in the same
//! session task so a slow file server cannot hold up an operator's Stop.
use std::time::Duration;

use sqlx::PgPool;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

use super::{Session, Sessions, commands};
use crate::printers::{Protocol, moonraker, store::Connection};
use crate::production::{Error, Receipt, Staged, Transfer};

pub(super) struct Command {
    transfer: Transfer,
    reply: oneshot::Sender<Result<Staged, Error>>,
}

impl Sessions {
    /// The trusted review is in-memory and dies with this session. Unlike
    /// polls, operator controls can run concurrently with the file worker.
    #[cfg(unix)]
    pub(crate) fn bed_changes(&self, id: Uuid) -> Result<tokio::sync::watch::Receiver<()>, Error> {
        self.tasks
            .lock()
            .map_err(|_poisoned| Error::Unavailable)?
            .get(&id)
            .map(|h| h.bed_changes.subscribe())
            .ok_or(Error::Unavailable)
    }

    pub(crate) async fn stage(&self, id: Uuid, transfer: Transfer) -> Result<Staged, Error> {
        let (reply, answer) = oneshot::channel();
        self.tasks
            .lock()
            .map_err(|_poisoned| Error::Unavailable)?
            .get(&id)
            .ok_or(Error::Unavailable)?
            .transfers
            .try_send(Command { transfer, reply })
            .map_err(|_closed| Error::Unavailable)?;
        answer.await.map_err(|_closed| Error::Unverified)?
    }
}

impl Session {
    pub(super) fn invalidate_bed(&self) {
        if let Ok(tasks) = self.tasks.lock()
            && let Some(handle) = tasks.get(&self.id)
        {
            handle.bed_changes.send_replace(());
        }
    }

    pub(super) async fn obey_stage(
        &mut self,
        command: Command,
        inbox: &mut mpsc::Receiver<commands::Command>,
    ) {
        let (printer, pool) = (self.printer.clone(), self.pool.clone());
        let mut file = std::pin::pin!(command.run(&printer, &pool));
        loop {
            let control = tokio::select! {
                biased;
                Some(control) = inbox.recv() => control,
                () = &mut file => return,
            };
            // Keep driving both futures; do not cancel an authorized control
            // when the file finishes, or stall the file's database commit.
            let mut operation = std::pin::pin!(self.obey(control));
            tokio::select! {
                () = &mut operation => {}
                () = &mut file => return operation.await,
            }
        }
    }
}

impl Command {
    async fn run(self, printer: &Connection, pool: &PgPool) {
        let result = self.stage_file(printer, pool).await;
        let _ = self.reply.send(result);
    }

    fn device<'a>(&self, printer: &'a Connection) -> Result<moonraker::FileTransfer<'a>, Error> {
        if self.reply.is_closed() || !self.transfer.matches(printer.revision, printer.model.id) {
            return Err(Error::Conflict);
        }
        if printer.protocol != Protocol::Moonraker {
            return Err(Error::Unsupported);
        }
        moonraker::FileTransfer::new(printer.target())
    }

    /// Only read the verified destination. For bed clearance finish with
    /// live readiness; for start decisions make the last device operation
    /// a byte comparison, including changes made during the idle probe.
    async fn probe(
        &self,
        pool: &PgPool,
        device: &moonraker::FileTransfer<'_>,
        slice: Option<&crate::production::u1::Slice>,
    ) -> Result<bool, Error> {
        #[cfg(unix)]
        if let Some(id) = self.transfer.verified_destination(pool).await? {
            let verify = device.verify(id, &self.transfer.bytes);
            if self.transfer.checks_start() {
                device.check_idle(slice).await?;
                verify.await?;
            } else {
                verify.await?;
                device.check_idle(slice).await?;
            }
            return Ok(true);
        }
        #[cfg(not(unix))]
        let _ = pool;
        device.check_idle(slice).await?;
        Ok(false)
    }

    async fn stage_file(&self, printer: &Connection, pool: &PgPool) -> Result<Staged, Error> {
        let transfer = &self.transfer;
        let device = self.device(printer)?;
        let deadline = Instant::now() + Duration::from_secs(30);
        // Don't block revocation during the live probe. Check the session,
        // job and grants again after it returns and before the network write.
        let slice = if printer.model.is_snapmaker_u1() {
            Some(transfer.inspect_u1().await?)
        } else {
            None
        };
        let verified = timeout_at(deadline, self.probe(pool, &device, slice.as_ref()))
            .await
            .map_err(|_elapsed| Error::Unavailable)??;
        if self.reply.is_closed() {
            return Err(Error::Conflict);
        }
        let (guard, id, fresh) = timeout_at(deadline, transfer.reserve(pool))
            .await
            .map_err(|_elapsed| Error::Unverified)??;
        if self.reply.is_closed() {
            return Err(Error::Conflict);
        }
        #[cfg(unix)]
        if verified {
            self.finish_review(guard, pool, &device, id, slice.as_ref())
                .await?;
            return Ok(Staged::Present);
        }
        if fresh {
            let upload = device.upload(id, transfer.bytes.clone(), &transfer.checksum);
            let result = timeout_at(deadline, upload)
                .await
                .map_err(|_elapsed| Error::Unverified)?;
            if matches!(result, Err(Error::UnexpectedPrint)) {
                transfer
                    .record_receipt(guard, Receipt::UnexpectedPrint)
                    .await?;
                return Err(Error::UnexpectedPrint);
            }
            result?;
        }
        timeout_at(deadline, device.verify(id, &transfer.bytes))
            .await
            .map_err(|_elapsed| Error::Unverified)??;
        if !fresh {
            return Ok(Staged::Present);
        }
        transfer.record_receipt(guard, Receipt::Verified).await?;
        Ok(Staged::Uploaded)
    }

    /// No automatic retry beyond the committed attempt. A dropped client
    /// before the POST cancels the send, not the durable reservation.
    #[cfg(unix)]
    async fn finish_review(
        &self,
        guard: sqlx::PgTransaction<'_>,
        pool: &PgPool,
        device: &moonraker::FileTransfer<'_>,
        id: Uuid,
        slice: Option<&crate::production::u1::Slice>,
    ) -> Result<(), Error> {
        let Some(attempt) = self.transfer.record_verification(guard).await? else {
            return Ok(());
        };
        let send = async {
            let slice = slice.ok_or(Error::Unsupported)?;
            attempt.protect("activate").await?;
            let expected = device.next_job().await?;
            // A hold promotion or history query may have stalled. Repeat
            // device checks and reacquire authority after the commit gap.
            device.check_idle(Some(slice)).await?;
            device.verify(id, &self.transfer.bytes).await?;
            let guard = attempt.guard(pool).await?;
            if self.reply.is_closed() {
                return Err(Error::Conflict);
            }
            device.start(id).await?;
            attempt.accepted(guard, &expected).await
        };
        if matches!(
            tokio::time::timeout(Duration::from_secs(30), send).await,
            Ok(Ok(()))
        ) {
            return Ok(());
        }
        // A lost notification leaves the live reference protected. The
        // workshop's unresolved marker already prevents replay or release.
        let _ = tokio::time::timeout(Duration::from_secs(3), attempt.protect("uncertain")).await;
        Err(Error::StartUncertain)
    }
}
