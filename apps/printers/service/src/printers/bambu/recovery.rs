//! The live dialog offer and its single attempt. Never infer a retry from elapsed time.

mod catalogue;
mod reading;

use std::num::NonZeroU64;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::time::Instant;
use uuid::Uuid;

use crate::printers::models::Model;
use crate::printers::recovery::{Action, AttemptView, Error, Request, View};
use reading::{Hms, Reading};

const WAIT: Duration = Duration::from_secs(10);
const REJECTION_NOTICE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fault {
    model: &'static str,
    job: NonZeroU64,
    code: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Candidate {
    fault: Fault,
    actions: &'static [Action],
    hms: Hms,
}

struct Offer {
    candidate: Candidate,
    token: Uuid,
}

impl Offer {
    fn matches(&self, request: Request) -> bool {
        self.token == request.offer && self.candidate.actions.contains(&request.action)
    }
}

#[derive(Default)]
pub(super) struct Recovery {
    reading: Reading,
    offer: Option<Offer>,
    attempt: Option<Attempt>,
}

#[derive(Clone)]
pub(in crate::printers) struct Attempt {
    fault: Fault,
    token: Uuid,
    action: Action,
    sequence: u32,
    sent: Instant,
    rejected: Option<Instant>,
    /// The printer has been seen leaving this prompt on this uninterrupted link.
    left_prompt: bool,
    disconnected: bool,
}

impl Recovery {
    pub(super) fn observe(&mut self, report: &Value, full: bool, controls: bool, now: Instant) {
        let status = self.reading.observe(report, full);
        if self.offer.as_ref().is_some_and(|offer| {
            let Candidate { fault, hms, .. } = offer.candidate;
            !controls
                || !self.reading.waiting_on(fault)
                || self.reading.safety_evidence(fault.code) != Some(hms)
        }) {
            self.offer = None;
        }
        if let Some(attempt) = &mut self.attempt {
            if status && self.reading.left(attempt.fault) {
                attempt.left_prompt = true;
                attempt.disconnected = false;
            }
            attempt.observe_reply(report, now);
        }
    }

    pub(super) fn view(&mut self, model: &Model, serial: &str, ready: bool, now: Instant) -> View {
        let candidate = ready.then(|| self.candidate(model, serial)).flatten();
        if let Some(attempt) = &self.attempt {
            if !candidate.is_some_and(|candidate| attempt.allows_new(candidate.fault, now)) {
                return attempt.view(ready.then_some(&self.reading), now);
            }
            self.attempt = None;
        }
        let Some(candidate) = candidate else {
            self.offer = None;
            return View::Unavailable;
        };
        if self
            .offer
            .as_ref()
            .is_none_or(|offer| offer.candidate != candidate)
        {
            self.offer = Some(Offer {
                candidate,
                token: Uuid::new_v4(),
            });
        }
        let offer = self.offer.as_ref().expect("offer just set");
        View::Offered {
            code: code(candidate.fault.code),
            offer: offer.token,
            actions: candidate.actions,
        }
    }

    fn candidate(&self, model: &Model, serial: &str) -> Option<Candidate> {
        let (job, code) = (self.reading.job()?, self.reading.code()?);
        let fault = Fault {
            model: model.id,
            job,
            code,
        };
        let actions = catalogue::actions(model, serial, code);
        if actions.is_empty() || !self.reading.waiting_on(fault) {
            return None;
        }
        Some(Candidate {
            fault,
            actions,
            hms: self.reading.safety_evidence(code)?,
        })
    }

    pub(super) fn send(
        &mut self,
        model: &Model,
        serial: &str,
        request: Request,
        now: Instant,
        queue: impl FnOnce(Value) -> Result<(), Error>,
    ) -> Result<View, Error> {
        self.view(model, serial, true, now);
        let offer = self
            .offer
            .as_ref()
            .filter(|offer| offer.matches(request))
            .ok_or(Error::Stale)?;
        let attempt = Attempt {
            fault: offer.candidate.fault,
            token: offer.token,
            action: request.action,
            sequence: sequence(),
            sent: now,
            rejected: None,
            left_prompt: false,
            disconnected: false,
        };
        queue(attempt.request())?;
        let view = View::Pending(attempt.details());
        self.offer = None;
        self.attempt = Some(attempt);
        Ok(view)
    }

    pub(super) fn take_attempt(&mut self) -> Option<Attempt> {
        self.attempt.take().map(Attempt::interrupt)
    }

    pub(super) fn attempt(&self) -> Option<&Attempt> {
        self.attempt.as_ref()
    }

    pub(super) fn restore_attempt(&mut self, attempt: Option<Attempt>) {
        self.attempt = attempt;
    }

    pub(super) fn disconnected(attempt: Option<&Attempt>) -> View {
        attempt.map_or(View::Unavailable, |attempt| {
            View::NotConfirmed(attempt.details())
        })
    }
}

impl Attempt {
    pub(super) fn interrupt(mut self) -> Self {
        self.disconnected = true;
        self.left_prompt = false;
        self
    }

    fn allows_new(&self, fault: Fault, now: Instant) -> bool {
        self.fault.job != fault.job
            || self.left_prompt
            || self
                .rejected
                .is_some_and(|at| now.duration_since(at) >= REJECTION_NOTICE)
    }

    fn view(&self, reading: Option<&Reading>, now: Instant) -> View {
        if let Some(outcome) = reading.and_then(|reading| self.observed_outcome(reading)) {
            return outcome;
        }
        let details = self.details();
        if self.rejected.is_some() {
            View::Rejected(details)
        } else if self.disconnected || reading.is_none() || now.duration_since(self.sent) >= WAIT {
            View::NotConfirmed(details)
        } else {
            View::Pending(details)
        }
    }

    fn observed_outcome(&self, reading: &Reading) -> Option<View> {
        let expects_print_to_continue = matches!(
            self.action,
            Action::RefillResume | Action::FixedResume | Action::ExtrudedContinue
        );
        if expects_print_to_continue
            && reading.job() == Some(self.fault.job)
            && reading.state() == Some("RUNNING")
        {
            return Some(View::Resumed(self.details()));
        }
        reading
            .left(self.fault)
            .then(|| View::Changed(self.details()))
    }

    fn details(&self) -> AttemptView {
        AttemptView {
            code: code(self.fault.code),
            offer: self.token,
            action: self.action,
        }
    }

    fn command(&self) -> &'static str {
        match self.action {
            Action::RefillResume | Action::FixedResume => "resume",
            _ => "ams_control",
        }
    }

    fn request(&self) -> Value {
        // The mapped wire operations are Bambu Studio's job-bound HMS resume and AMS done/resume.
        // Never send a generic resume or accept the job, command, or arguments from the browser.
        let sequence = self.sequence.to_string();
        let command = self.command();
        match self.action {
            Action::RefillResume | Action::FixedResume => json!({"print": {
                "command": command, "sequence_id": sequence, "param": "reserve",
                "err": self.fault.code.to_string(), "job_id": self.fault.job.to_string(),
            }}),
            action => json!({"print": {
                "command": command, "sequence_id": sequence,
                "param": if action == Action::ExtrudedContinue { "done" } else { "resume" },
            }}),
        }
    }

    fn observe_reply(&mut self, report: &Value, now: Instant) {
        let print = &report["print"];
        let sequence = print["sequence_id"]
            .as_u64()
            .or_else(|| print["sequence_id"].as_str()?.parse().ok());
        if print["command"] == self.command()
            && sequence == Some(u64::from(self.sequence))
            && print["result"] == "fail"
        {
            self.rejected.get_or_insert(now);
        }
    }
}

fn code(value: u32) -> String {
    format!("{:04X}-{:04X}", value >> 16, value & 0xFFFF)
}

/// Client correlation range, distinct from the "0" used by ordinary controls.
fn sequence() -> u32 {
    // The first field of a random UUID is 32 random bits.
    let (random, ..) = Uuid::new_v4().as_fields();
    1_000_000_000 + random % 1_000_000_000
}

#[cfg(test)]
mod tests;
