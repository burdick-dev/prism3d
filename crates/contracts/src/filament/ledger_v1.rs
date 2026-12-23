//! Filament's recorded usage attribution, correction and spool replacement.

use std::{future::Future, num::NonZeroU64, pin::Pin};

use super::stock_v1::{Mass, SpoolId};
use crate::{
    host::identity_v1::{Caller, IdentityError},
    ids::uuid_id,
    machines::usage_v1::{FeedId, UsageFactId, UsageRevision},
};

/// Version of the in-process Filament ledger interface.
pub const VERSION: u16 = 1;

uuid_id!(
    /// Equality token for a Filament attribution and the evidence under review.
    AttributionRevision
);
uuid_id!(
    /// One human command and its retry, in this Filament installation.
    OperationId
);

/// The producing feed and logical fact, not a mutable spool or a replay cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UsageKey {
    pub source: FeedId,
    pub fact: UsageFactId,
}

/// Why a retained usage fact has not charged stock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unassigned {
    MissingOccupancy,
    AmbiguousOccupancy,
    MissingSpool,
}

/// Retained source fact with the owner's mapping and applied charge, if any.
#[derive(Debug, Clone, PartialEq)]
pub struct Attribution {
    pub key: UsageKey,
    pub revision: AttributionRevision,
    pub evidence: UsageRevision,
    pub mapping: Mapping,
}

/// The source job and its evidence survive even without a resolved spool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mapping {
    Unassigned(Unassigned),
    Assigned(Charge),
}

/// A full revised fact is actionable only after the recovery window is verified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionDecision {
    Apply,
    Duplicate,
    Stale,
}

impl Attribution {
    /// Compare a fact from a validated page to the retained owner record. Source
    /// generation and cursor are verified by the caller before reaching here.
    ///
    /// # Errors
    /// Returns `Conflict` if the source identity or immutable subject changed,
    /// or one revision has different evidence.
    pub fn check_revision(
        &self,
        source: FeedId,
        incoming: &UsageRevision,
    ) -> Result<RevisionDecision, LedgerError> {
        use std::cmp::Ordering::{Equal, Greater, Less};

        let old = &self.evidence;
        if source != self.key.source
            || incoming.fact_id != self.key.fact
            || incoming.fact_id != old.fact_id
            || incoming.machine_id != old.machine_id
            || incoming.job_id != old.job_id
            || incoming.position != old.position
        {
            return Err(LedgerError::Conflict);
        }
        match incoming.revision.cmp(&old.revision) {
            Less => Ok(RevisionDecision::Stale),
            Equal if incoming == old => Ok(RevisionDecision::Duplicate),
            Equal => Err(LedgerError::Conflict),
            Greater => Ok(RevisionDecision::Apply),
        }
    }

    /// Verify that a proposed attribution is still the exact unresolved record.
    /// The owner also checks authority, spool eligibility and supporting evidence.
    ///
    /// # Errors
    /// Returns `Conflict` if review state changed or was resolved already.
    pub fn check_resolution(&self, resolution: ResolveAttribution) -> Result<(), LedgerError> {
        if resolution.key == self.key
            && resolution.expected == self.revision
            && matches!(self.mapping, Mapping::Unassigned(_))
        {
            Ok(())
        } else {
            Err(LedgerError::Conflict)
        }
    }
}

/// Filament retains the deducted amount separately from the reported amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Charge {
    spool: SpoolId,
    original_net_milligrams: NonZeroU64,
    reported: Option<Mass>,
    deducted: Mass,
}

/// A signed adjustment expressed without negative inventory weights.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InventoryDelta {
    None,
    Deduct(Mass),
    Refund(Mass),
}

/// Commit this updated charge and its delta to the assigned spool together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChargeChange {
    pub charge: Charge,
    pub delta: InventoryDelta,
}

impl Charge {
    /// Reconstitute a retained charge, or open one with zero deducted.
    ///
    /// # Errors
    /// Returns `Conflict` if the record claims to have deducted more than reported.
    pub fn new(
        spool: SpoolId,
        original_net_milligrams: NonZeroU64,
        reported: Option<Mass>,
        deducted: Mass,
    ) -> Result<Self, LedgerError> {
        if deducted > reported.unwrap_or(Mass(0)) {
            return Err(LedgerError::Conflict);
        }
        Ok(Self {
            spool,
            original_net_milligrams,
            reported,
            deducted,
        })
    }

    /// Return the spool currently carrying this charge.
    #[must_use]
    pub fn spool(self) -> SpoolId {
        self.spool
    }

    /// Return the starting weight when the fact was first assigned.
    #[must_use]
    pub fn original_net_milligrams(self) -> NonZeroU64 {
        self.original_net_milligrams
    }

    /// Return quantized usage; absent is not measured zero.
    #[must_use]
    pub fn reported(self) -> Option<Mass> {
        self.reported
    }

    /// Return the amount this fact actually took from stock.
    #[must_use]
    pub fn deducted(self) -> Mass {
        self.deducted
    }

    /// Compare a new usage amount (on the original basis) with the last report.
    /// Cap increases at current remaining stock; cap refunds at actual deduction.
    #[must_use]
    pub fn revise(self, reported: Option<Mass>, remaining: Mass) -> ChargeChange {
        let Mass(before) = self.reported.unwrap_or(Mass(0));
        let Mass(now) = reported.unwrap_or(Mass(0));
        let Mass(taken) = self.deducted;
        let next = if now >= before {
            // taken <= before, so this sum is at most now.
            taken + (now - before).min(remaining.0)
        } else {
            taken.min(now)
        };
        let delta = if next > taken {
            InventoryDelta::Deduct(Mass(next - taken))
        } else if next < taken {
            InventoryDelta::Refund(Mass(taken - next))
        } else {
            InventoryDelta::None
        };
        ChargeChange {
            charge: Self {
                reported,
                deducted: Mass(next),
                ..self
            },
            delta,
        }
    }

    /// Transfer one retained charge during replacement. `budget` is the stock
    /// still available on the replacement for this entry (zero if not carrying).
    /// No refund is posted on the deleted spool.
    #[must_use]
    pub fn on_replacement(self, target: SpoolId, budget: Mass) -> ChargeChange {
        let deducted = self.deducted.min(budget);
        ChargeChange {
            charge: Self {
                spool: target,
                deducted,
                ..self
            },
            delta: if deducted.0 == 0 {
                InventoryDelta::None
            } else {
                InventoryDelta::Deduct(deducted)
            },
        }
    }
}

/// Bind a reviewed unassigned fact to a spool using the exact reviewed revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolveAttribution {
    pub key: UsageKey,
    pub expected: AttributionRevision,
    pub spool: SpoolId,
}

/// Decide whether replacement also carries the old inventory deductions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarryUsage {
    Carry,
    KeepHistoryOnly,
}

/// Replace a spool added in error without deleting the history that refers to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReplaceSpool {
    pub from: SpoolId,
    pub replacement: SpoolId,
    pub carry_usage: CarryUsage,
}

/// Only Filament may run these actions; source owners do not write the ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerAction {
    Resolve(ResolveAttribution),
    Replace(ReplaceSpool),
}

/// A retry must use the same operation ID, action, and authenticated principal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedgerCommand {
    pub id: OperationId,
    pub action: LedgerAction,
}

impl LedgerCommand {
    /// Verify equality with the durable command selected under the authenticated
    /// principal. The adapter returns its receipt, not a second ledger mutation.
    ///
    /// # Errors
    /// Returns `Conflict` if the committed request differs.
    pub fn check_retry(self, committed: Self) -> Result<(), LedgerError> {
        if self == committed {
            Ok(())
        } else {
            Err(LedgerError::Conflict)
        }
    }
}

/// Stable result returned on an identical retry, even if the source was deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerReceipt {
    Resolved {
        key: UsageKey,
        revision: AttributionRevision,
        charge: Charge,
    },
    Replaced {
        from: SpoolId,
        replacement: SpoolId,
        deducted: Mass,
    },
}

/// No refusal changes the assignment, stock or source history.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LedgerError {
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error("the spool or usage fact is not present")]
    Missing,
    #[error("the command, usage revision or reviewed state conflicts with retained evidence")]
    Conflict,
    #[error("the spool or action is not eligible")]
    Refused,
    #[error("Filament cannot verify or commit the requested change")]
    Unavailable,
    #[error("committed command history cannot be verified")]
    HistoryUnverifiable,
}

/// Human review and repair on Filament-owned records. Machines supplies facts
/// via its existing read ports, not by calling this writer.
pub trait UsageLedger: Send + Sync {
    /// Check current inventory maintenance authority before revealing a fact.
    /// `Ok(None)` means no retained attribution with this key.
    ///
    /// # Errors
    /// Refuses unauthorized or unverifiable reads.
    fn attribution<'a>(
        &'a self,
        caller: &'a Caller,
        key: UsageKey,
    ) -> Pin<Box<dyn Future<Output = Result<Option<Attribution>, LedgerError>> + Send + 'a>>;

    /// Verify current inventory maintenance authority and serialize with
    /// receiver application. Commit all history transfers, stock changes and the
    /// receipt atomically in Filament's store.
    ///
    /// # Errors
    /// Refuses unauthorized, stale, ineligible or unverifiable commands.
    fn apply<'a>(
        &'a self,
        caller: &'a Caller,
        command: LedgerCommand,
    ) -> Pin<Box<dyn Future<Output = Result<LedgerReceipt, LedgerError>> + Send + 'a>>;
}
