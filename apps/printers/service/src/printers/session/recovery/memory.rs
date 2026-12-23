//! Keep the last queued attempt for the same physical printer across session replacement.
//! The offer itself always dies with its link. Only observed new evidence clears this record.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use uuid::Uuid;

use crate::printers::bambu::RecoveryAttempt;
use crate::printers::recovery::{Error, View};
use crate::printers::store::Connection;

#[derive(Clone, Default)]
pub(in crate::printers::session) struct Memory(Arc<Mutex<HashMap<Uuid, Remembered>>>);

struct Remembered {
    serial: String,
    attempt: RecoveryAttempt,
}

impl Memory {
    pub(in crate::printers::session) fn for_binding(
        &self,
        printer: &Connection,
    ) -> Option<RecoveryAttempt> {
        let entries = self.0.lock().expect("recovery attempt registry");
        let found = entries.get(&printer.id)?;
        (printer.serial.as_deref() == Some(&found.serial)).then(|| found.attempt.clone())
    }

    pub(in crate::printers::session) fn forget(&self, printer: Uuid) {
        self.0
            .lock()
            .expect("recovery attempt registry")
            .remove(&printer);
    }

    pub(super) fn record(
        &self,
        printer: &Connection,
        send: impl FnOnce() -> Result<(View, RecoveryAttempt), Error>,
    ) -> Result<View, Error> {
        let serial = printer.serial.clone().ok_or(Error::Stale)?;
        let mut entries = self.0.lock().map_err(|_poisoned| Error::Unreachable)?;
        let (view, attempt) = send()?;
        entries.insert(printer.id, Remembered { serial, attempt });
        Ok(view)
    }
}
