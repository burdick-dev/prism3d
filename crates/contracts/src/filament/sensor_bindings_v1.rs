//! Filament's saved place sensor assignments for one release-registered source.
//! No provider configuration, discovery, sensor values, or equipment control.

use std::{
    collections::{HashMap, HashSet},
    future::Future,
    pin::Pin,
    sync::Arc,
};

use crate::{
    binding::Binding,
    observations::{
        dryer_inputs_v1::{DryerInputScope, MeterBinding},
        measurements_v1::{
            BindingScope, Capability, PlaceId, Resource, SourceGeneration, SourceId,
        },
    },
};

/// Version of this in-process interface.
pub const VERSION: u16 = 1;

/// The exact normalized source namespace assigned to a projection publisher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SensorSource {
    pub id: SourceId,
    pub generation: SourceGeneration,
}

/// Release-local permission to read and conditionally hold a source's assignments.
pub struct SensorBindingGrant {
    registration: Binding,
    source: SensorSource,
}

impl SensorBindingGrant {
    pub(crate) fn registration(&self) -> Binding {
        self.registration.clone()
    }

    pub(crate) fn source(&self) -> SensorSource {
        self.source
    }
}

/// Filament's verifier for the registered source.
pub struct SensorBindingAccess {
    registration: Binding,
    source: SensorSource,
}

/// Register a publisher for one source generation. Filament keeps the verifier.
#[must_use]
pub fn bind_sensor_source(source: SensorSource) -> (SensorBindingGrant, SensorBindingAccess) {
    let registration = Binding::new();
    (
        SensorBindingGrant {
            registration: registration.clone(),
            source,
        },
        SensorBindingAccess {
            registration,
            source,
        },
    )
}

/// A saved-assignment read or fence cannot safely be established.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SensorBindingError {
    #[error("the publisher is not registered for this source")]
    Forbidden,
    #[error("the registered source is no longer current")]
    StaleSource,
    #[error("Filament cannot establish the current assignments or their fence")]
    Unavailable,
}

/// Saved roles in one consistent read, not the configured devices available for discovery.
pub struct SensorBindingSnapshot {
    registration: Binding,
    channels: Vec<BindingScope>,
    dryers: Vec<DryerInputScope>,
}

impl SensorBindingSnapshot {
    /// Exact assigned humidity, temperature, power and cumulative energy scopes.
    #[must_use]
    pub fn channels(&self) -> &[BindingScope] {
        &self.channels
    }

    /// Exact paired scopes for enabled automatic dryers.
    #[must_use]
    pub fn dryers(&self) -> &[DryerInputScope] {
        &self.dryers
    }
}

/// Saved assignments present before and after provider I/O, protected until drop.
#[must_use = "retain the hold through the short owner-local publication commit"]
pub struct SensorBindingHold {
    unchanged: SensorBindingSnapshot,
    guard: Arc<dyn Send + Sync>,
}

impl SensorBindingHold {
    /// Keep the existing fence alive through a dispatched publication even
    /// if the caller drops its future. This carries no assignment or grant.
    #[must_use = "drop only after the publication transaction finishes"]
    pub fn retain_for_commit(&self) -> impl Send + Sync + use<> {
        self.guard.clone()
    }

    /// Unchanged assignments, not new assignments seen only after the provider read.
    #[must_use]
    pub fn unchanged(&self) -> &SensorBindingSnapshot {
        &self.unchanged
    }

    pub(crate) fn matches(&self, registration: &Binding) -> bool {
        registration.matches(&self.unchanged.registration)
    }
}

impl SensorBindingAccess {
    /// Verify a grant before looking up source state or saved assignments.
    ///
    /// # Errors
    /// `Forbidden` for a foreign registration, even for the same source.
    pub fn authorize(
        &self,
        grant: &SensorBindingGrant,
    ) -> Result<SensorSource, SensorBindingError> {
        if !self.registration.matches(&grant.registration) {
            return Err(SensorBindingError::Forbidden);
        }
        Ok(self.source)
    }

    /// Check that a previously read snapshot came from this exact registration.
    ///
    /// # Errors
    /// `Forbidden` for another grant or a snapshot from another registration.
    pub fn authorize_snapshot(
        &self,
        grant: &SensorBindingGrant,
        before: &SensorBindingSnapshot,
    ) -> Result<SensorSource, SensorBindingError> {
        let source = self.authorize(grant)?;
        if !self.registration.matches(&before.registration) {
            return Err(SensorBindingError::Forbidden);
        }
        Ok(source)
    }

    /// Build a scoped view from one consistent read of the current saved assignments.
    ///
    /// # Errors
    /// Refuses another registration or inconsistent assignment evidence.
    pub fn snapshot(
        &self,
        grant: &SensorBindingGrant,
        channels: Vec<BindingScope>,
        dryers: Vec<DryerInputScope>,
    ) -> Result<SensorBindingSnapshot, SensorBindingError> {
        let source = self.authorize(grant)?;
        if !consistent(source, &channels, &dryers) {
            return Err(SensorBindingError::Unavailable);
        }
        Ok(SensorBindingSnapshot {
            registration: self.registration.clone(),
            channels,
            dryers,
        })
    }

    /// Compute the exact intersection after acquiring a guard that protects
    /// the second snapshot against binding and detector-enable changes.
    ///
    /// # Errors
    /// `Forbidden` for snapshots or a grant from another registration.
    pub fn intersect_under_hold(
        &self,
        grant: &SensorBindingGrant,
        before: &SensorBindingSnapshot,
        current: SensorBindingSnapshot,
        guard: impl Send + Sync + 'static,
    ) -> Result<SensorBindingHold, SensorBindingError> {
        self.authorize_snapshot(grant, before)?;
        self.authorize_snapshot(grant, &current)?;
        let previous_roles: HashMap<_, _> = before
            .channels
            .iter()
            .filter_map(|scope| Some((place_role(scope)?, scope)))
            .collect();
        let previous_dryers: HashMap<_, _> = before
            .dryers
            .iter()
            .map(|scope| (scope.binding().place(), scope))
            .collect();
        let channels = current
            .channels
            .into_iter()
            .filter(|scope| {
                place_role(scope).and_then(|role| previous_roles.get(&role)) == Some(&scope)
            })
            .collect();
        let dryers = current
            .dryers
            .into_iter()
            .filter(|scope| previous_dryers.get(&scope.binding().place()) == Some(&scope))
            .collect();
        Ok(SensorBindingHold {
            unchanged: SensorBindingSnapshot {
                registration: self.registration.clone(),
                channels,
                dryers,
            },
            guard: Arc::new(guard),
        })
    }
}

fn place_role(scope: &BindingScope) -> Option<(PlaceId, Capability)> {
    match scope.resource {
        Resource::Place(place) => Some((place, scope.series.capability)),
        Resource::Machine(_) => None,
    }
}

fn consistent(source: SensorSource, channels: &[BindingScope], dryers: &[DryerInputScope]) -> bool {
    let Some(roles) = channel_assignments(source, channels) else {
        return false;
    };
    let mut places = HashSet::new();
    dryers.iter().all(|scope| {
        places.insert(scope.binding().place()) && dryer_matches_channels(*scope, &roles)
    })
}

fn channel_assignments(
    source: SensorSource,
    channels: &[BindingScope],
) -> Option<HashMap<(PlaceId, Capability), &BindingScope>> {
    let mut roles = HashMap::new();
    for channel in channels {
        let role = place_role(channel)?;
        let series = channel.series;
        if (series.source, series.generation) != (source.id, source.generation)
            || series.capability == Capability::FanSpeed
            || !channel.contains(channel.from)
            || roles.insert(role, channel).is_some()
        {
            return None;
        }
    }
    Some(roles)
}

fn dryer_matches_channels(
    scope: DryerInputScope,
    roles: &HashMap<(PlaceId, Capability), &BindingScope>,
) -> bool {
    let binding = scope.binding();
    let place = binding.place();
    let power = roles.get(&(place, Capability::Power));
    let energy = roles.get(&(place, Capability::Energy));
    power.is_some_and(|channel| covers_meter(channel, binding.power(), scope))
        && match (binding.energy(), energy) {
            (None, None) => true,
            (Some(meter), Some(channel)) => covers_meter(channel, meter, scope),
            (None, Some(_)) | (Some(_), None) => false,
        }
}

fn covers_meter(channel: &BindingScope, meter: MeterBinding, scope: DryerInputScope) -> bool {
    channel.revision == meter.revision
        && channel.series == meter.series
        && channel.from <= scope.from()
        && channel
            .until
            .is_none_or(|end| scope.until().is_some_and(|until| until <= end))
}

/// Source-scoped reads and a post-provider-read fence at the Filament owner.
pub trait SensorBindings: Send + Sync {
    /// Verify the registered source and read only its current saved assignments.
    /// A healthy source with no assignments returns an empty snapshot.
    ///
    /// # Errors
    /// Refuses foreign, stale or unverifiable source state.
    fn current<'a>(
        &'a self,
        grant: &'a SensorBindingGrant,
    ) -> Pin<Box<dyn Future<Output = Result<SensorBindingSnapshot, SensorBindingError>> + Send + 'a>>;

    /// After provider I/O, recheck exact assignments under a fence shared with
    /// relevant Filament writes. Hold it only through the bounded local
    /// publication, never across provider I/O. The publisher must separately
    /// order source replacement with acceptance.
    ///
    /// # Errors
    /// Refuses foreign snapshots, stale sources and unverifiable fences.
    fn hold_unchanged<'a>(
        &'a self,
        grant: &'a SensorBindingGrant,
        before: &'a SensorBindingSnapshot,
    ) -> Pin<Box<dyn Future<Output = Result<SensorBindingHold, SensorBindingError>> + Send + 'a>>;
}
