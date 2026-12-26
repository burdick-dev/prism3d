//! Capability-separated publication and recovery for the Filament detector.

use std::num::NonZeroU32;

use prism3d_contracts::filament::sensor_bindings_v1::SensorBindingHold;
use prism3d_contracts::observations::dryer_inputs_v1::{
    DryerInput, DryerInputAccess, DryerInputBinding, DryerInputCursor, DryerInputGrant,
    DryerInputPage, DryerInputReplay, DryerInputWriteAccess, DryerInputWriteGrant,
    DryerInputWriter, DryerReplayError, DryerWriteError, DryerWriteOutcome,
};
use tokio::sync::broadcast;

use super::{MAX_ROWS, Observations, Reply, Store};

impl Observations {
    /// Bind the projection publisher, not a standalone measurement producer.
    pub fn dryer_writer(&self, access: DryerInputWriteAccess) -> impl DryerInputWriter + use<> {
        Writer {
            store: self.store.clone(),
            notices: self.dryer_notices.clone(),
            access,
        }
    }

    /// Bind one registered detector to its own replay verifier.
    pub fn dryer_reader(&self, access: DryerInputAccess) -> impl DryerInputReplay + use<> {
        Reader {
            store: self.store.clone(),
            access,
        }
    }

    /// Wake the trusted router after a pair commits. Lagged receivers must
    /// reconcile from the durable cursor, never infer evidence from a notice.
    #[must_use]
    pub fn subscribe_dryer(&self) -> broadcast::Receiver<DryerInputBinding> {
        self.dryer_notices.subscribe()
    }
}

struct Writer {
    store: Store,
    notices: broadcast::Sender<DryerInputBinding>,
    access: DryerInputWriteAccess,
}

async fn publish(
    store: Store,
    input: DryerInput,
    fence: impl Send,
    notices: broadcast::Sender<DryerInputBinding>,
) -> Result<DryerWriteOutcome, DryerWriteError> {
    let result = store.submit_dryer(input).await;
    drop(fence);
    if result == Ok(DryerWriteOutcome::Committed) {
        let _ = notices.send(input.binding());
    }
    result
}

async fn completion(
    task: tokio::task::JoinHandle<Result<DryerWriteOutcome, DryerWriteError>>,
) -> Result<DryerWriteOutcome, DryerWriteError> {
    task.await.map_err(|error| {
        tracing::warn!(%error, "dryer publication task failed");
        DryerWriteError::Unavailable
    })?
}

impl DryerInputWriter for Writer {
    fn submit<'a>(
        &'a self,
        grant: &'a DryerInputWriteGrant,
        hold: &'a SensorBindingHold,
        input: DryerInput,
    ) -> Reply<'a, DryerWriteOutcome, DryerWriteError> {
        Box::pin(async move {
            self.access.authorize(grant, hold, input)?;
            // As in Filament's assignment save, caller cancellation can lose
            // the response, but must not release the guard during COMMIT.
            let task = tokio::spawn(publish(
                self.store.clone(),
                input,
                hold.retain_for_commit(),
                self.notices.clone(),
            ));
            completion(task).await
        })
    }
}

struct Reader {
    store: Store,
    access: DryerInputAccess,
}

impl DryerInputReplay for Reader {
    fn catch_up<'a>(
        &'a self,
        grant: &'a DryerInputGrant,
        after: Option<DryerInputCursor>,
        limit: NonZeroU32,
    ) -> Reply<'a, DryerInputPage, DryerReplayError> {
        Box::pin(async move {
            let authorized = self.access.authorize(grant)?;
            self.store
                .replay_dryer(authorized, after, limit.min(MAX_ROWS))
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_stopped_publication_task_cannot_acknowledge_an_input() {
        // Unlike a dropped caller, a stopped worker has no outcome to report.
        let task = tokio::spawn(std::future::pending());
        task.abort();
        assert_eq!(completion(task).await, Err(DryerWriteError::Unavailable));
    }
}
