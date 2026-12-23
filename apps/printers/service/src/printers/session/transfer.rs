//! One transfer at a time per printer. Keep serving controls in the same
//! session task so a slow file server cannot hold up an operator's Stop.
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

use super::{Session, Sessions, commands};
use crate::printers::transfer::{Continuation, Error, Receipt, Request, Reservation, Staged};
#[cfg(unix)]
use crate::printers::transfer::{Protection, StartAttempt, Verification};
use crate::printers::u1::Slice;
use crate::printers::{Protocol, moonraker, store::Connection};

pub(super) struct Command(Box<dyn Queued>);

// Erase only what goes into the shared queue. The caller's workflow errors
// and guard types remain typed on both sides of the oneshot.
trait Queued: Send {
    fn run(self: Box<Self>, printer: &Connection) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
}

struct Transfer<C: Continuation> {
    request: Request,
    continuation: C,
    reply: oneshot::Sender<Result<Staged, C::Error>>,
}

impl Sessions {
    /// The trusted review is in-memory and dies with this session. Unlike
    /// polls, operator controls can run concurrently with the file worker.
    #[cfg(unix)]
    pub fn bed_changes(&self, id: Uuid) -> Result<tokio::sync::watch::Receiver<()>, Error> {
        self.tasks
            .lock()
            .or(Err(Error::Unavailable))?
            .get(&id)
            .map(|h| h.bed_changes.subscribe())
            .ok_or(Error::Unavailable)
    }

    /// Queue an owned request and its trusted workflow continuation. Refuse
    /// immediately when the printer's bounded queue cannot accept more work.
    pub async fn stage<C: Continuation>(
        &self,
        id: Uuid,
        request: Request,
        continuation: C,
    ) -> Result<Staged, C::Error> {
        let (reply, answer) = oneshot::channel();
        self.tasks
            .lock()
            .or(Err(Error::Unavailable))?
            .get(&id)
            .ok_or(Error::Unavailable)?
            .transfers
            .try_send(Command(Box::new(Transfer {
                request,
                continuation,
                reply,
            })))
            .or(Err(Error::Unavailable))?;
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
        let printer = self.printer.clone();
        let mut file = command.0.run(&printer);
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

impl<C: Continuation> Queued for Transfer<C> {
    fn run(self: Box<Self>, printer: &Connection) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move {
            let result = self.stage_file(printer).await;
            let _ = self.reply.send(result);
        })
    }
}

impl<C: Continuation> Transfer<C> {
    fn device<'a>(&self, printer: &'a Connection) -> Result<moonraker::FileTransfer<'a>, Error> {
        if self.reply.is_closed()
            || self.request.revision != Some(printer.revision)
            || self.request.model.as_deref() != Some(printer.model.id)
        {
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
        device: &moonraker::FileTransfer<'_>,
        slice: Option<&Slice>,
    ) -> Result<Option<Uuid>, C::Error> {
        #[cfg(unix)]
        match self.continuation.verified_destination().await? {
            Some(Verification::ReadbackLast(id)) => {
                device.check_idle(slice).await?;
                device.verify(id, &self.request.bytes).await?;
                return Ok(Some(id));
            }
            Some(Verification::ReadinessLast(id)) => {
                device.verify(id, &self.request.bytes).await?;
                device.check_idle(slice).await?;
                return Ok(Some(id));
            }
            None => {}
        }
        device.check_idle(slice).await?;
        Ok(None)
    }

    async fn stage_file(&self, printer: &Connection) -> Result<Staged, C::Error> {
        let device = self.device(printer)?;
        let deadline = Instant::now() + Duration::from_secs(30);
        // Don't block revocation during the live probe. Check the session,
        // job and grants again after it returns and before the network write.
        let slice = if printer.model.is_snapmaker_u1() {
            Some(
                self.request
                    .reviewed
                    .inspect(self.request.bytes.clone())
                    .await?,
            )
        } else {
            None
        };
        let verified = timeout_at(deadline, self.probe(&device, slice.as_ref()))
            .await
            .map_err(|_elapsed| Error::Unavailable)??;
        if self.reply.is_closed() {
            return Err(Error::Conflict.into());
        }
        let Reservation {
            destination: id,
            guard,
            fresh,
        } = timeout_at(deadline, self.continuation.reserve())
            .await
            .map_err(|_elapsed| Error::Unverified)??;
        if self.reply.is_closed() {
            return Err(Error::Conflict.into());
        }
        #[cfg(unix)]
        if let Some(verified) = verified {
            if fresh || verified != id {
                return Err(Error::Conflict.into());
            }
            self.finish_review(guard, &device, id, slice.as_ref())
                .await?;
            return Ok(Staged::Present);
        }
        #[cfg(not(unix))]
        let _ = verified;
        if !fresh {
            self.verify(&device, id, deadline).await?;
            return Ok(Staged::Present);
        }
        self.upload(&device, id, deadline, guard).await
    }

    async fn verify(
        &self,
        device: &moonraker::FileTransfer<'_>,
        id: Uuid,
        deadline: Instant,
    ) -> Result<(), Error> {
        timeout_at(deadline, device.verify(id, &self.request.bytes))
            .await
            .map_err(|_elapsed| Error::Unverified)?
    }

    async fn upload(
        &self,
        device: &moonraker::FileTransfer<'_>,
        id: Uuid,
        deadline: Instant,
        guard: C::Guard,
    ) -> Result<Staged, C::Error> {
        let upload = device.upload(id, self.request.bytes.clone(), &self.request.checksum);
        let result = timeout_at(deadline, upload)
            .await
            .or(Err(Error::Unverified))?;
        if matches!(result, Err(Error::UnexpectedPrint)) {
            self.continuation
                .record_receipt(guard, Receipt::UnexpectedPrint)
                .await?;
            return Err(Error::UnexpectedPrint.into());
        }
        result?;
        self.verify(device, id, deadline).await?;
        self.continuation
            .record_receipt(guard, Receipt::Verified)
            .await?;
        Ok(Staged::Uploaded)
    }

    /// No automatic retry beyond the committed attempt. A dropped client
    /// before the POST cancels the send, not the durable reservation.
    #[cfg(unix)]
    async fn finish_review(
        &self,
        guard: C::Guard,
        device: &moonraker::FileTransfer<'_>,
        id: Uuid,
        slice: Option<&Slice>,
    ) -> Result<(), C::Error> {
        let Some(attempt) = self.continuation.record_verification(guard).await? else {
            return Ok(());
        };
        let send = async {
            let slice = slice.ok_or(Error::Unsupported)?;
            attempt.protect(Protection::Activate).await?;
            let expected = device.next_job().await?;
            // A hold promotion or history query may have stalled. Repeat
            // device checks and reacquire authority after the commit gap.
            device.check_idle(Some(slice)).await?;
            device.verify(id, &self.request.bytes).await?;
            let guard = attempt.guard().await?;
            if self.reply.is_closed() {
                return Err(Error::Conflict.into());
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
        let _ = tokio::time::timeout(
            Duration::from_secs(3),
            attempt.protect(Protection::Uncertain),
        )
        .await;
        Err(Error::StartUncertain.into())
    }
}
