use std::sync::Arc;

use sqlx::PgPool;

use super::Sessions;
use crate::printers::protocol::{BambuObservation, RecordBambuMode};
use crate::printers::store::{self, Connection};

impl Sessions {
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
    use crate::printers::protocol::{DeveloperMode, Protocol};
    use uuid::Uuid;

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
            door_sensor: false,
        };
        let observed = BambuObservation {
            mode: DeveloperMode::Off,
            conclusive_seen: true,
        };
        assert!(!accept_mode(&pool, &printer, observed).await);
        Ok(())
    }
}
