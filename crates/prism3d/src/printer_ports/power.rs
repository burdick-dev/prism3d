//! Temporary transaction adapter for the bundled shared schema. The Home
//! Assistant owner supplies the authenticated connection; only Machines uses
//! it to drive an outlet that it has verified and locked.

use std::{future::Future, pin::Pin};

use printer_service::{PowerConnection, PowerProvider, PowerSource, permissions::Decision};
use prism3d_home_assistant::{
    Connect, ProviderError, SavedConnection, Socket, load_manual_connection,
};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

pub(super) struct Provider(pub PgPool);

impl PowerProvider for Provider {
    fn load(&self) -> Decision<'_, Option<PowerSource>> {
        Box::pin(async {
            Ok(load_manual_connection(&self.0)
                .await?
                .map(|saved| PowerSource {
                    url: saved.credentials.url.clone(),
                    connection: Box::new(Connection(saved)),
                }))
        })
    }
}

struct Connection(SavedConnection);

impl PowerConnection for Connection {
    fn socket(&self) -> Pin<Box<dyn Future<Output = Result<Socket, ProviderError>> + Send + '_>> {
        Box::pin(self.0.credentials.socket())
    }

    fn lock_binding<'a>(
        &'a self,
        tx: &'a mut PgConnection,
        printer: Uuid,
        revision: Uuid,
    ) -> Decision<'a, bool> {
        Box::pin(async move {
            // Match the authenticated credential, not a saved revision: an
            // identical credential save can refresh the revision.
            sqlx::query_scalar::<_, bool>(
                "select true
                 from printer_power_bindings b
                 join home_assistant_connection c on c.url = b.connection_url
                 where b.printer_id = $1 and b.revision = $2
                   and c.url = $3 and c.source_id = $4 and c.access_token = $5
                 for update of b for share of c",
            )
            .bind(printer)
            .bind(revision)
            .bind(&self.0.credentials.url)
            .bind(self.0.source_id)
            .bind(self.0.credentials.token())
            .fetch_optional(tx)
            .await
            .map(|found| found.is_some())
        })
    }
}
