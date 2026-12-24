//! Automatic callers receive only an advisory, never calibration data or pixels.
//! The trigger owns the job identity and must recheck it after camera I/O.
use uuid::Uuid;

use super::{Calibration, PlateAdvisory, photograph, store};
use crate::database::Pool;
#[cfg(unix)]
use crate::database::Transaction;
use crate::printers::{Cameras, store::Connection};

pub struct Probe {
    printer: Uuid,
    calibration: Calibration,
}

impl Probe {
    /// Load under the caller's printer lock, but do not keep it while capturing.
    #[cfg(unix)]
    pub async fn configured(db: &mut Transaction<'_>, printer: Uuid) -> sqlx::Result<Option<Self>> {
        if !store::enabled(db, printer).await? {
            return Ok(None);
        }
        let calibration = store::load(db, printer).await?;
        Ok(Some(Self {
            printer,
            calibration,
        }))
    }

    #[cfg(unix)]
    pub fn revision(&self) -> Uuid {
        self.calibration.revision
    }

    pub async fn run(self, pool: &Pool, cameras: &Cameras, context: Uuid) -> PlateAdvisory {
        match photograph(
            pool,
            cameras,
            self.printer,
            self.calibration,
            true,
            Some(context),
        )
        .await
        {
            Ok((_, Some(result))) => result.verdict,
            _ => PlateAdvisory::Unavailable,
        }
    }

    #[cfg(unix)]
    pub async fn current(
        db: &mut Transaction<'_>,
        printer: Uuid,
        revision: Uuid,
    ) -> sqlx::Result<bool> {
        store::current(db, printer, revision).await
    }
}

pub(in crate::printers) fn observe(
    pool: &Pool,
    cameras: &Cameras,
    printer: &Connection,
    job: Uuid,
    revision: Uuid,
) {
    let (pool, cameras) = (pool.clone(), cameras.clone());
    let (id, binding) = (printer.id, printer.revision);
    // The session must continue polling and accepting Stop while the camera is busy.
    tokio::spawn(async move {
        if let Err(error) = preparation(&pool, &cameras, id, binding, job, revision).await {
            tracing::warn!(%job, %error, "preparation plate check failed");
        }
    });
}

async fn preparation(
    pool: &Pool,
    cameras: &Cameras,
    printer: Uuid,
    binding: Uuid,
    job: Uuid,
    revision: Uuid,
) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    if !store::claim(&mut tx, printer, binding, job, revision).await? {
        return Ok(());
    }
    let probe = Probe {
        printer,
        calibration: store::load(&mut tx, printer).await?,
    };
    tx.commit().await?;
    let advisory = probe.run(pool, cameras, job).await;
    store::publish(pool, printer, binding, job, revision, advisory).await
}

#[cfg(test)]
mod tests;
