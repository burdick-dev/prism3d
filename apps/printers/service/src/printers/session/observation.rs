use std::sync::Arc;

use sqlx::PgPool;
use sqlx::types::chrono::{DateTime, Utc};
use tokio::sync::mpsc;

use super::{Command, Jobs, Live, PrinterStatus, Session, Sessions};
use crate::printers::finish_photo::Candidate;
use crate::printers::job_records;
use crate::printers::protocol::{BambuObservation, RecordBambuMode};
use crate::printers::store::{self, Connection};
use crate::printers::usage::OccupancyStamps;

impl Session {
    /// Save the evidence from this poll before fetching any image.
    pub(super) async fn saved(
        &mut self,
        jobs: &mut Jobs,
        update: &PrinterStatus,
        observed_at: DateTime<Utc>,
        finished: Option<(String, Candidate)>,
        inbox: &mut mpsc::Receiver<Command>,
    ) -> Option<Command> {
        {
            // Equipment edits share this gate. A saved status does not
            // entitle a retired session to publish later evidence.
            let configuration = self.configuration.clone();
            let _gate = configuration.lock().await;
            if !store::session_is_current(&self.pool, &self.printer).await {
                return None;
            }
            let stamps = self.record_materials(update, observed_at).await;
            self.track(jobs, update, &stamps).await;
            if let Some((job, candidate)) = finished
                && store::still_current(&self.pool, self.id, candidate.revision).await
            {
                self.keep_picture(&self.finish_photos, job, candidate.image);
            }
        }
        self.fetch_plate_image(update, inbox).await
    }

    async fn track(&self, jobs: &mut Jobs, update: &PrinterStatus, stamps: &OccupancyStamps) {
        let accepted = match jobs
            .observe_with_occupancy(&self.pool, update, stamps)
            .await
        {
            Ok(active) => active,
            Err(error) => {
                tracing::warn!(printer = %self.id, %error, "printer job was not recorded");
                return;
            }
        };
        if let Some(job) = accepted
            && let Some(cameras) = &self.cameras
        {
            let layer = update.readings.as_ref().and_then(|r| r.details.layer);
            jobs.recorder
                .observe(&self.pool, cameras, &self.printer, job, layer);
        }
        if let Some((job, calibration)) = jobs.take_preparation()
            && let Some(cameras) = &self.cameras
        {
            crate::printers::plate_check::observe(
                &self.pool,
                cameras,
                &self.printer,
                job,
                calibration,
            );
        }
        self.correlate().await;
    }

    async fn correlate(&self) {
        if self.printer.model.is_snapmaker_u1()
            && let Live::Moonraker(live) = &self.live
            && let Some(evidence) = live.dispatch_evidence()
            && let Err(error) = job_records::correlate(&self.pool, &self.printer, evidence).await
        {
            tracing::warn!(printer = %self.id, %error, "printer job correlation failed");
        }
    }
}

impl Sessions {
    pub(in crate::printers) fn files_port(&self) -> Option<u16> {
        self.bambu_files
    }

    pub(super) fn mode_recorder(&self, pool: &PgPool, printer: &Connection) -> RecordBambuMode {
        let (pool, printer, configuration) = (
            pool.clone(),
            Arc::new(printer.clone()),
            self.configuration.clone(),
        );
        Arc::new(move |observed| {
            let (pool, printer, configuration) =
                (pool.clone(), printer.clone(), configuration.clone());
            Box::pin(async move {
                // A binding edit can retire a reader, but cannot replace it between accepting
                // evidence and revoking its consent. Neither waits here for an MQTT report.
                let _gate = configuration.lock().await;
                accept_mode(&pool, &printer, observed).await
            })
        })
    }
}

async fn accept_mode(pool: &PgPool, printer: &Connection, observed: BambuObservation) -> bool {
    store::record_mode(pool, printer, observed)
        .await
        .unwrap_or_else(|error| {
            tracing::warn!(printer = %printer.id, %error, "Bambu mode was not saved");
            false
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::printers::models;
    use crate::printers::protocol::{BambuControls, DeveloperMode, Protocol, Target};
    use crate::printers::store::Changes;
    use std::task::{Context, Poll, Waker};
    use uuid::Uuid;

    #[tokio::test]
    async fn a_model_edit_winning_the_lock_cannot_pass_manual_consent_to_its_successor()
    -> Result<(), sqlx::Error> {
        let db = test_support::postgres().await;
        let pool = &db.pool;
        crate::migrate(pool).await.expect("migrate");
        let target = Target {
            address: "printer.test",
            username: None,
            serial: Some("serial"),
            secret: Some("code"),
        };
        let outgoing = store::NewPrinter {
            name: "X1C",
            location: None,
            camera_rotation: None,
            target,
            model: models::find("bambu-x1c").unwrap(),
        }
        .insert(
            pool,
            Some((DeveloperMode::Unverified, BambuControls::Manual)),
            None,
        )
        .await?;
        let (id, revision) = (outgoing.id, outgoing.revision);
        assert_eq!(store::manual_for(pool, &outgoing).await?, Some(true));

        let sessions = Sessions::default();
        let edit_gate = sessions.configuration().lock().await;
        let record = sessions.mode_recorder(pool, &outgoing);
        let mut off = record(BambuObservation {
            mode: DeveloperMode::Off,
            conclusive_seen: true,
        });
        // The reader classified Off, but the edit already holds the configuration lock.
        assert_eq!(
            off.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Pending
        );
        let successor_revision = Uuid::new_v4();
        let changes = Changes {
            name: "P1S",
            location: None,
            model: models::find("bambu-p1s").unwrap(),
            target,
            reconnect: false,
            camera: None,
            camera_rotation: None,
            revision,
            restart_as: Some(successor_revision),
            observed_bambu_version: None,
            developer_mode: None,
            bambu_manual: None,
        };
        assert!(store::update(pool, id, changes).await?);
        let successor = store::connection(pool, id).await?.unwrap();
        assert_eq!(successor.revision, successor_revision);
        assert_eq!(store::manual_for(pool, &successor).await?, Some(false));
        drop(edit_gate);
        assert!(
            !off.await,
            "retired evidence cannot write to the new revision"
        );

        let record = sessions.mode_recorder(pool, &successor);
        assert!(record(BambuObservation::default()).await);
        assert_eq!(store::manual_for(pool, &successor).await?, Some(false));
        Ok(())
    }

    #[tokio::test]
    async fn a_closed_store_cannot_accept_a_live_observation() -> Result<(), sqlx::Error> {
        let pool = PgPool::connect_lazy("postgres://127.0.0.1/prism3d_test")?;
        pool.close().await;
        let printer = Connection {
            id: Uuid::new_v4(),
            revision: Uuid::new_v4(),
            bambu_observation_version: 0,
            protocol: Protocol::Bambu,
            address: "printer.test".into(),
            username: None,
            token: None,
            serial: None,
            model: crate::printers::models::find("bambu-x1c").unwrap(),
        };
        let observed = BambuObservation {
            mode: DeveloperMode::Off,
            conclusive_seen: true,
        };
        assert!(!accept_mode(&pool, &printer, observed).await);
        Ok(())
    }
}
