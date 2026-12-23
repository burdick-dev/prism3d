use chrono::{DateTime, Utc};

use crate::{binding::Binding, ids::uuid_id, machines::MachineId};

use super::{ReadError, Series, TimeRange, WriteError};

uuid_id!(
    /// Filament's durable local place identity.
    PlaceId
);
uuid_id!(
    /// Resource owner's equality token for one saved binding.
    BindingRevision
);

/// Domain resource whose measurements a caller wants to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resource {
    Machine(MachineId),
    Place(PlaceId),
}

/// Domain owners that can delegate scoped measurement reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceOwner {
    Machines,
    Filament,
}

impl Resource {
    fn owner(self) -> ResourceOwner {
        match self {
            Self::Machine(_) => ResourceOwner::Machines,
            Self::Place(_) => ResourceOwner::Filament,
        }
    }
}

/// One exact resource binding and permitted interval, narrowed if necessary.
/// The start is inclusive and the end, when given, exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BindingScope {
    pub resource: Resource,
    pub revision: BindingRevision,
    pub series: Series,
    pub from: DateTime<Utc>,
    pub until: Option<DateTime<Utc>>,
}

impl BindingScope {
    /// Whether this interval permits evidence at the given observation time.
    #[must_use]
    pub fn contains(self, at: DateTime<Utc>) -> bool {
        self.from <= at && self.until.is_none_or(|end| at < end)
    }

    /// Whether the entire requested range fits inside the grant.
    #[must_use]
    pub fn covers(self, range: TimeRange) -> bool {
        self.from <= range.start() && self.until.is_none_or(|end| range.end() <= end)
    }
}

/// A release-issued assignment for one exact producer series.
///
/// ```compile_fail
/// use prism3d_contracts::observations::measurements_v1::{ProducerGrant, Series};
/// fn claim(series: Series) -> ProducerGrant { series.into() }
/// ```
pub struct ProducerGrant(Binding);

/// Observations' verifier for a registered producer assignment.
pub struct ProducerAccess {
    binding: Binding,
    assigned: Series,
}

/// Create a release-local producer assignment and its corresponding verifier.
#[must_use]
pub fn bind_producer(assigned: Series) -> (ProducerGrant, ProducerAccess) {
    let binding = Binding::new();
    (
        ProducerGrant(binding.clone()),
        ProducerAccess { binding, assigned },
    )
}

impl ProducerAccess {
    /// Check assignment before looking up source state or deduplication.
    ///
    /// # Errors
    /// `Forbidden` for a different registration or series.
    pub fn authorize(&self, grant: &ProducerGrant, series: Series) -> Result<(), WriteError> {
        if !self.binding.matches(&grant.0) || series != self.assigned {
            return Err(WriteError::Forbidden);
        }
        Ok(())
    }
}

/// Graph/latest access does not imply access to unreduced recovery inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadPurpose {
    History,
    Recovery,
}

/// Short-lived proof from the registered resource owner, not a durable grant.
///
/// ```compile_fail
/// use prism3d_contracts::observations::measurements_v1::{BindingScope, HistoryGrant};
/// fn claim(scope: BindingScope) -> HistoryGrant { scope.into() }
/// ```
pub struct HistoryGrant {
    binding: Binding,
    purpose: ReadPurpose,
    scope: BindingScope,
}

/// Held only by the registered resource owner, not a screen or provider.
pub struct HistoryIssuer {
    binding: Binding,
    owner: ResourceOwner,
}

/// Observations' verifier for a registered domain owner's delegated reads.
pub struct HistoryAccess(Binding);

/// Create a release-local read issuer and its corresponding verifier.
#[must_use]
pub fn bind_reader(owner: ResourceOwner) -> (HistoryIssuer, HistoryAccess) {
    let binding = Binding::new();
    (
        HistoryIssuer {
            binding: binding.clone(),
            owner,
        },
        HistoryAccess(binding),
    )
}

impl HistoryIssuer {
    /// Issue only from authoritative binding state and current resource policy,
    /// including current Host admission/permission for a person. `scope` may
    /// narrow, but must never broaden, the owner's verified effective interval.
    ///
    /// # Errors
    /// `Forbidden` for another owner's resource or an empty/inverted interval.
    pub fn issue(
        &self,
        scope: BindingScope,
        purpose: ReadPurpose,
    ) -> Result<HistoryGrant, ReadError> {
        if scope.resource.owner() != self.owner || !scope.contains(scope.from) {
            return Err(ReadError::Forbidden);
        }
        Ok(HistoryGrant {
            binding: self.binding.clone(),
            purpose,
            scope,
        })
    }
}

impl HistoryAccess {
    /// Check the issuer and operation before disclosing any state. The trusted
    /// adapters must keep the binding and permission current through the read;
    /// this proof checks provenance, not revocation.
    ///
    /// # Errors
    /// `Forbidden` for another registration or purpose.
    pub fn authorize(
        &self,
        grant: &HistoryGrant,
        purpose: ReadPurpose,
    ) -> Result<BindingScope, ReadError> {
        if !self.0.matches(&grant.binding) || grant.purpose != purpose {
            return Err(ReadError::Forbidden);
        }
        Ok(grant.scope)
    }

    /// Check an entire history range before evaluating it or reporting its state.
    ///
    /// # Errors
    /// `Forbidden` for a mismatched registration, purpose, or out-of-scope range.
    pub fn authorize_range(
        &self,
        grant: &HistoryGrant,
        range: TimeRange,
    ) -> Result<BindingScope, ReadError> {
        let scope = self.authorize(grant, ReadPurpose::History)?;
        if !scope.covers(range) {
            return Err(ReadError::Forbidden);
        }
        Ok(scope)
    }
}
