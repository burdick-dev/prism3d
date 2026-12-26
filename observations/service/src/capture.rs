//! Owner-side capture policy. The release serializes edits, binding changes
//! and new inputs here, before dispatch to any optional recording sink.

mod stream;

use std::{collections::HashMap, num::NonZeroU16, sync::Arc};

use chrono::{DateTime, Utc};
use prism3d_contracts::{
    host::identity_v1::{Action, Caller, Identity},
    observations::{
        capture_v1::{
            Change, Configuration, Consumer, Impact, PHASES, PURPOSES, Phase, PolicyError, Purpose,
            Revision, RuleImpact, RuleInput, Sampling, Settings,
        },
        measurements_v1::{Observation, ProducerGrant, Series, WriteError, bind_producer},
    },
};
use uuid::Uuid;

pub use stream::Selection;
use stream::Stream;

/// Trusted installation handle. Do not give producers or Settings access to
/// the registry, buffer or control clock. A new handle starts with capture off.
pub struct Capture {
    identity: Arc<dyn Identity>,
    settings: Settings,
    applied_at: Option<DateTime<Utc>>,
    streams: HashMap<Series, Stream>,
    buffer_limit: NonZeroU16,
}

impl Capture {
    /// Set a hard per-series sample bound, not a reservation or a polling rate.
    #[must_use]
    pub fn new(identity: Arc<dyn Identity>, buffer_limit: NonZeroU16) -> Self {
        Self {
            identity,
            settings: Settings {
                revision: Uuid::new_v4().into(),
                configuration: Configuration::default(),
            },
            applied_at: None,
            streams: HashMap::new(),
            buffer_limit,
        }
    }

    /// Read the revision and the corresponding editable settings together.
    ///
    /// # Errors
    /// Refuses callers without current Host Admin permission.
    pub async fn settings(&self, caller: &Caller) -> Result<Settings, PolicyError> {
        self.identity.authorize(caller, Action::Administer).await?;
        Ok(self.settings.clone())
    }

    /// Compare every state, not just the currently active one. An override
    /// masking a profile edit leaves that cell out of the impact list.
    ///
    /// # Errors
    /// Refuses unauthorized, stale or invalid edits just like `apply`.
    pub async fn preview(
        &self,
        caller: &Caller,
        edit: &Settings,
    ) -> Result<Vec<Impact>, PolicyError> {
        self.validate(caller, edit).await?;
        let mut impacts = Vec::new();
        for (&series, stream) in &self.streams {
            let changes = changes(
                series,
                &stream.consumers,
                &self.settings.configuration,
                &edit.configuration,
            );
            if !changes.is_empty() {
                impacts.push(Impact {
                    series,
                    bindings: stream.consumers.iter().map(|c| c.scope).collect(),
                    changes,
                });
            }
        }
        Ok(impacts)
    }

    /// Replace all settings atomically at the owner's effective time. Update
    /// active windows even when no input arrives between disabling and resuming.
    ///
    /// # Errors
    /// Refuses unauthorized, stale, invalid or out-of-order changes.
    pub async fn apply(
        &mut self,
        caller: &Caller,
        edit: Settings,
        at: DateTime<Utc>,
    ) -> Result<Revision, PolicyError> {
        self.validate(caller, &edit).await?;
        if self.applied_at.is_some_and(|last| at < last)
            || self.streams.values().any(|stream| at < stream.watermark)
        {
            return Err(PolicyError::Conflict);
        }
        for (&series, stream) in &mut self.streams {
            stream.configure(series, &edit.configuration, stream.phase, at);
        }
        self.settings.configuration = edit.configuration;
        self.applied_at = Some(at);
        Ok(self.advance())
    }

    async fn validate(&self, caller: &Caller, edit: &Settings) -> Result<(), PolicyError> {
        self.identity.authorize(caller, Action::Administer).await?;
        if self.settings.revision != edit.revision {
            return Err(PolicyError::Conflict);
        }
        let config = &edit.configuration;
        if config
            .assignments
            .values()
            .any(|id| !config.profiles.contains_key(id))
        {
            return Err(PolicyError::MissingProfile);
        }
        if config.profiles.values().any(|profile| {
            profile.name.trim().is_empty() || profile.name.chars().any(char::is_control)
        }) {
            return Err(PolicyError::InvalidName);
        }
        Ok(())
    }

    fn advance(&mut self) -> Revision {
        self.settings.revision = Uuid::new_v4().into();
        self.settings.revision
    }

    /// Begin one capture window with the complete owner-verified binding set.
    /// Rebinding starts a new window and invalidates the previous producer.
    ///
    /// # Errors
    /// Refuses missing, mismatched, inactive or backdated bindings.
    pub fn register(
        &mut self,
        series: Series,
        consumers: Vec<Consumer>,
        phase: Phase,
        at: DateTime<Utc>,
    ) -> Result<ProducerGrant, WriteError> {
        if consumers.is_empty()
            || consumers
                .iter()
                .any(|c| c.scope.series != series || !c.scope.contains(at))
        {
            return Err(WriteError::Forbidden);
        }
        if self.applied_at.is_some_and(|last| at < last)
            || self
                .streams
                .get(&series)
                .is_some_and(|stream| at < stream.watermark)
        {
            return Err(WriteError::Conflict);
        }
        let (grant, access) = bind_producer(series);
        let mut stream = Stream::new(access, consumers, phase, at);
        stream.configure(series, &self.settings.configuration, phase, at);
        self.streams.insert(series, stream);
        self.advance();
        Ok(grant)
    }

    /// Retire a window before replacing its source, or after its last consumer leaves.
    pub fn retire(&mut self, series: Series) {
        if self.streams.remove(&series).is_some() {
            self.advance();
        }
    }

    /// Apply a reported phase transition, including states with no measurements.
    ///
    /// # Errors
    /// Rejects stale producers and transitions predating the policy or selected evidence.
    pub fn transition(
        &mut self,
        grant: &ProducerGrant,
        series: Series,
        phase: Phase,
        at: DateTime<Utc>,
    ) -> Result<(), WriteError> {
        let stream = self.streams.get_mut(&series).ok_or(WriteError::Forbidden)?;
        stream.access.authorize(grant, series)?;
        if at < stream.watermark {
            return Err(WriteError::Conflict);
        }
        stream.configure(series, &self.settings.configuration, phase, at);
        Ok(())
    }

    /// Select destinations for one new normalized observation. This is not a
    /// durable acknowledgment, a retry check, or permission to act on a device.
    ///
    /// # Errors
    /// Rejects another producer, series or observation outside all active bindings.
    pub fn select(
        &mut self,
        grant: &ProducerGrant,
        input: Observation,
    ) -> Result<Selection, WriteError> {
        let stream = self
            .streams
            .get_mut(&input.series)
            .ok_or(WriteError::Forbidden)?;
        stream.access.authorize(grant, input.series)?;
        if !stream
            .consumers
            .iter()
            .any(|c| c.scope.contains(input.observed_at))
        {
            return Err(WriteError::Forbidden);
        }
        Ok(stream.select(input, self.buffer_limit))
    }

    /// Owner-only pre-event evidence for this window, oldest arrival first.
    /// Consumers still need their own grants and exact time bounds.
    #[must_use]
    pub fn buffered(&self, series: Series) -> Option<impl Iterator<Item = &Observation>> {
        self.streams.get(&series).map(|stream| stream.buffer.iter())
    }

    /// Whether a purpose has lost coverage since registration, even when no
    /// input arrived during an interruption. Absence is not complete coverage.
    #[must_use]
    pub fn interrupted(&self, series: Series, purpose: Purpose) -> Option<bool> {
        self.streams.get(&series)?.interrupted(purpose)
    }

    /// Owner-only policy status, including breaks too brief to produce a reading.
    #[must_use]
    pub fn rule_inputs(&self, series: Series) -> Option<&[RuleInput]> {
        self.streams
            .get(&series)
            .map(|stream| stream.rules.as_slice())
    }
}

fn changes(
    series: Series,
    consumers: &[Consumer],
    current: &Configuration,
    proposed: &Configuration,
) -> Vec<Change> {
    let mut changes = Vec::new();
    for phase in PHASES {
        for purpose in PURPOSES {
            let before = current.resolve(series, phase, purpose);
            let after = proposed.resolve(series, phase, purpose);
            if before == after {
                continue;
            }
            let mut change = Change {
                phase,
                purpose,
                before,
                after,
                rules: Vec::new(),
            };
            if purpose == Purpose::Detector && before.sampling != after.sampling {
                change.rules = rule_changes(consumers, before.sampling, after.sampling);
            }
            changes.push(change);
        }
    }
    changes
}

fn rule_changes(consumers: &[Consumer], before: Sampling, after: Sampling) -> Vec<RuleImpact> {
    let mut rules = Vec::new();
    for consumer in consumers {
        for input in &consumer.requirements {
            rules.push(RuleImpact {
                binding: consumer.scope,
                rule: input.rule,
                before: input.detail.check(before),
                after: input.detail.check(after),
            });
        }
    }
    rules
}
