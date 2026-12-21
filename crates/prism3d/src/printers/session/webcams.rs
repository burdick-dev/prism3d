//! Moonraker sessions poll over HTTP, without a persistent notification
//! socket. Recheck once a minute and immediately after a reconnect.

use crate::printers::{Protocol, moonraker::webcams, store};
use std::time::Duration;
use tokio::time::Instant;

#[derive(Default)]
pub(super) struct Refresh {
    next: Option<Instant>,
}

impl Refresh {
    pub async fn check(&mut self, session: &super::Session, online: bool) {
        let printer = &session.printer;
        if printer.protocol != Protocol::Moonraker {
            return;
        }
        let report = if online {
            if self.next.is_some_and(|next| next > Instant::now()) {
                return;
            }
            self.next = Some(Instant::now() + Duration::from_secs(60));
            webcams::discover(
                &printer.address,
                printer.token.as_deref(),
                printer.model.is_snapmaker_u1(),
            )
            .await
        } else if self.next.take().is_some() {
            None
        } else {
            return;
        };
        if let Err(error) = store::record_webcams(&session.pool, printer, report).await {
            tracing::warn!(printer = %printer.id, %error, "webcam list was not saved");
        }
    }
}
