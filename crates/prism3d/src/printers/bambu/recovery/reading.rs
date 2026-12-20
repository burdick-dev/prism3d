//! Recovery evidence is deliberately not read from the UI's merged status. A full report must
//! be self-contained: it cannot inherit an absent native job ID, error, or safety field.

use std::num::NonZeroU64;

use serde_json::{Map, Value};

use super::Fault;
use crate::printers::bambu::{device, errors};

#[derive(Default)]
pub(super) struct Reading {
    fields: Map<String, Value>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Hms {
    Clear,
    Related { attr: u64, code: u64 },
}

const IDENTITY: &[&str] = &[
    "job_id",
    "task_id",
    "subtask_id",
    "subtask_name",
    "gcode_file",
];
const OTHER: &[&str] = &[
    "print_error",
    "gcode_state",
    "job_attr",
    "hms",
    "stat",
    "home_flag",
];

impl Reading {
    pub(super) fn observe(&mut self, report: &Value, full: bool) -> bool {
        let Some(print) = report["print"].as_object() else {
            return false;
        };
        if print
            .get("command")
            .is_some_and(|command| command != "push_status")
        {
            return false;
        }
        if full || self.job_changed(print) {
            self.fields.clear();
        } else if print.get("gcode_state").and_then(Value::as_str) == Some("PAUSE")
            && self.state() != Some("PAUSE")
        {
            self.fields.remove("print_error");
        }
        for &key in IDENTITY.iter().chain(OTHER) {
            if let Some(value) = print.get(key) {
                self.fields.insert(key.into(), value.clone());
            }
        }
        true
    }

    fn job_changed(&self, update: &Map<String, Value>) -> bool {
        // Field types are stable for a printer; if its identity evidence changes type, require
        // it to establish the other fields again instead of combining two reports.
        IDENTITY.iter().any(|key| {
            update
                .get(*key)
                .zip(self.fields.get(*key))
                .is_some_and(|(now, then)| now != then)
        }) || matches!(self.state(), Some("IDLE" | "FINISH" | "FAILED"))
            && matches!(
                update.get("gcode_state").and_then(Value::as_str),
                Some("RUNNING" | "PREPARE" | "PAUSE")
            )
    }

    pub(super) fn job(&self) -> Option<NonZeroU64> {
        let job = self.fields.get("job_id")?;
        NonZeroU64::new(job.as_u64().or_else(|| job.as_str()?.parse().ok())?)
    }

    pub(super) fn code(&self) -> Option<u32> {
        u32::try_from(device::bits(self.fields.get("print_error")?)?).ok()
    }

    pub(super) fn state(&self) -> Option<&str> {
        self.fields.get("gcode_state")?.as_str()
    }

    pub(super) fn waiting_on(&self, fault: Fault) -> bool {
        self.job() == Some(fault.job)
            && self.code() == Some(fault.code)
            && self.state() == Some("PAUSE")
    }

    pub(super) fn left(&self, fault: Fault) -> bool {
        self.job().is_some_and(|job| job != fault.job)
            || self.job() == Some(fault.job)
                && (matches!(self.state(), Some("RUNNING" | "IDLE" | "FINISH" | "FAILED"))
                    || self.code().is_some_and(|code| code != fault.code))
    }

    /// `None` means unsafe or ambiguous. A matching HMS entry, if present, binds the slot too.
    pub(super) fn safety_evidence(&self, fault: u32) -> Option<Hms> {
        // Bambu Studio's `check_resume_condition` requires non-laser processing (job_attr[7:4]).
        // Absence isn't evidence. The published models in the allowlist all have a door sensor.
        if (self.job_attr()? >> 4) & 0xF > 1 || !self.door_closed() {
            return None;
        }
        self.hms(fault)
    }

    fn job_attr(&self) -> Option<u32> {
        let attr = self.fields.get("job_attr")?;
        u32::try_from(attr.as_u64().or_else(|| attr.as_str()?.parse().ok())?).ok()
    }

    fn door_closed(&self) -> bool {
        self.fields
            .get("stat")
            .or_else(|| self.fields.get("home_flag"))
            .and_then(device::door_flag)
            == Some(false)
    }

    fn hms(&self, fault: u32) -> Option<Hms> {
        // An accompanying HMS entry can identify the same AMS unit/slot. Anything unrelated
        // (including an unknown module or a heater fault) leaves recovery at the printer.
        match self.fields.get("hms")?.as_array()?.as_slice() {
            [] => Some(Hms::Clear),
            [entry] => {
                let attr = device::bits(entry.get("attr")?)?;
                let code = device::bits(entry.get("code")?)?;
                errors::supports_recovery_fault(attr, code, fault)
                    .then_some(Hms::Related { attr, code })
            }
            _ => None,
        }
    }
}
