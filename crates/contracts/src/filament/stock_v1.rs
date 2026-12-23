//! Filament-owned stock and physical placement, not printer control.

use std::{future::Future, num::NonZeroU32, pin::Pin};

use crate::{
    binding::Binding,
    host::identity_v1::{Caller, IdentityError},
    ids::uuid_id,
    machines::{
        ReportedTag,
        readiness_v1::{PlacementRequirement, PlacementReview, PlacementTarget},
    },
};

pub use crate::observations::measurements_v1::PlaceId;

/// Version of the in-process stock and placement interfaces.
pub const VERSION: u16 = 1;

uuid_id!(
    /// Durable Filament spool record, not a printed code, tag or catalog ID.
    SpoolId
);

/// Catalog product identity; not a physical spool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilamentId(pub String);

/// Catalog color identity; not the display name or the reported RGB value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorId(pub String);

/// A nonnegative inventory weight in whole milligrams (thousandths of a gram).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mass(pub u64);

/// A physical place, and its location within that place if applicable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub place: PlaceId,
    pub spot: Spot,
}

/// Holding has no `Placement`; an unnumbered location still has a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Spot {
    Unnumbered,
    Storage { column: NonZeroU32, row: NonZeroU32 },
    Ams(NonZeroU32),
}

/// The catalog can recognize a reported description without identifying stock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogMatch {
    pub filament: FilamentId,
    pub color: ColorId,
}

/// Stock as recorded by Filament, not an estimate reported by a printer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StockSpool {
    pub spool: SpoolId,
    pub material: Option<String>,
    pub catalog_color: Option<ColorId>,
    pub remaining: Mass,
    /// `None` means Holding, not on order or archived.
    pub placement: Option<Placement>,
}

/// Independent slot results; an unknown tag or matching color proves no move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotStock {
    pub place: Option<Placement>,
    pub tagged: Option<StockSpool>,
    /// Recorded in-stock occupants, in stock order, including any ambiguity.
    pub placed: Vec<StockSpool>,
    pub catalog_match: Option<CatalogMatch>,
}

/// Production's advisory lookup for one material, optional exact catalog color,
/// and minimum inventory weight. Not a reservation or dispatch preflight.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StockMatch {
    pub material: String,
    pub color: Option<ColorId>,
    pub minimum: Mass,
}

impl StockMatch {
    /// Check the criteria on a spool already selected from in-stock records.
    #[must_use]
    pub fn matches(&self, spool: &StockSpool) -> bool {
        spool
            .material
            .as_ref()
            .is_some_and(|material| material.eq_ignore_ascii_case(&self.material))
            && self
                .color
                .as_ref()
                .is_none_or(|color| spool.catalog_color.as_ref() == Some(color))
            && spool.remaining >= self.minimum
    }
}

/// Read errors distinguish unverified authority and an installed owner's outage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum StockReadError {
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error("the caller is not registered for this stock match")]
    Forbidden,
    #[error("Filament cannot serve the stock read")]
    Unavailable,
}

/// Inputs for the slot view; the Host mediates proof for the Filament audience.
pub trait SlotStockReader: Send + Sync {
    /// Check current inventory admission before resolving this exact slot. The
    /// tag and description come from owner-recorded evidence for the slot, not
    /// from identifiers a caller can submit. A missing record returns absent
    /// fields, not `Unavailable`.
    ///
    /// # Errors
    /// Rejects unverified admission or an unavailable inventory read.
    fn resolve_slot<'a>(
        &'a self,
        caller: &'a Caller,
        slot: &'a PlacementTarget,
    ) -> Pin<Box<dyn Future<Output = Result<SlotStock, StockReadError>> + Send + 'a>>;
}

/// Opaque release registration for Production's stock match only.
///
/// ```compile_fail
/// use prism3d_contracts::filament::stock_v1::{StockMatch, StockMatchGrant};
/// fn forge(query: StockMatch) -> StockMatchGrant { query.into() }
/// ```
pub struct StockMatchGrant(Binding);

/// Filament's verifier for its registered Production stock reader.
pub struct StockMatchAccess(Binding);

/// Wire the optional Production–Filament matching pair at release composition.
#[must_use]
pub fn bind_stock_match() -> (StockMatchGrant, StockMatchAccess) {
    let binding = Binding::new();
    (StockMatchGrant(binding.clone()), StockMatchAccess(binding))
}

impl StockMatchAccess {
    /// Check the grant before disclosing inventory or its availability.
    ///
    /// # Errors
    /// Returns `Forbidden` for a different registration.
    pub fn authorize(&self, grant: &StockMatchGrant) -> Result<(), StockReadError> {
        if self.0.matches(&grant.0) {
            Ok(())
        } else {
            Err(StockReadError::Forbidden)
        }
    }
}

/// Only the release-registered Production match caller receives this port.
pub trait StockMatcher: Send + Sync {
    /// Return in-stock matches in Filament's stock order, including Holding.
    /// Omitted Filament has no port; no match on a healthy owner is an empty list.
    ///
    /// # Errors
    /// Rejects a foreign grant or an unavailable read without returning stock.
    fn match_stock<'a>(
        &'a self,
        grant: &'a StockMatchGrant,
        query: &'a StockMatch,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<StockSpool>, StockReadError>> + Send + 'a>>;
}

/// Filament's local placement precondition, in stock order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacementExpectation {
    pub destination: Placement,
    pub occupants: Vec<SpoolId>,
}

/// Whether this explicit placement also links the currently reported RFID tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlacementIntent {
    PlaceOnly,
    LinkTag(ReportedTag),
    /// Transfer from a former holder to a still-unreported manual holder.
    TransferFrom(PlaceId),
}

impl PlacementIntent {
    /// The Machines-side requirement to verify under the placement hold.
    #[must_use]
    pub fn requirement(&self) -> PlacementRequirement<'_> {
        match self {
            Self::PlaceOnly => PlacementRequirement::Unchanged,
            Self::LinkTag(tag) => PlacementRequirement::ReportedTag(tag),
            Self::TransferFrom(_) => PlacementRequirement::UnreportedExternal,
        }
    }
}

/// An explicit human placement into a current machine slot, not a device move.
pub struct ConfirmPlacement<'a> {
    pub spool: SpoolId,
    /// The exact Machines review presented alongside the local expectation.
    pub reviewed: &'a PlacementReview,
    pub expected: PlacementExpectation,
    pub intent: PlacementIntent,
}

/// What that commit recorded. Displaced spools keep their former homes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacementResult {
    pub placed: Placement,
    pub displaced: Vec<SpoolId>,
}

/// A refusal changes neither a spool's place nor its tags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PlacementError {
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error(transparent)]
    Machines(#[from] crate::machines::readiness_v1::PlacementError),
    #[error("the spool or place is not present")]
    Missing,
    #[error("the mapped destination, occupants, source place or local tag record changed")]
    Changed,
    #[error("the spool or requested placement is not eligible")]
    Refused,
    #[error("a prerequisite or the placement commit could not be verified")]
    Unavailable,
}

impl PlacementExpectation {
    /// Compare local state under the Filament write lock. Machines' separate
    /// review hold must span the local commit, not just this check.
    ///
    /// # Errors
    /// Returns `Changed` if the destination or occupants differ.
    pub fn check(
        &self,
        destination: Placement,
        occupants: &[SpoolId],
    ) -> Result<(), PlacementError> {
        if self.destination == destination && self.occupants == occupants {
            Ok(())
        } else {
            Err(PlacementError::Changed)
        }
    }
}

/// Filament records the placement; Machines provides protected current input.
pub trait MachinePlacementWriter: Send + Sync {
    /// Verify current Host inventory and machine assignment authority, then
    /// fence Machines' evidence and check local placement state through commit.
    /// Check the original review deadline immediately before committing.
    ///
    /// # Errors
    /// Refuses stale, missing, unauthorized or unverifiable placement.
    fn confirm_placement<'a>(
        &'a self,
        caller: &'a Caller,
        command: &'a ConfirmPlacement<'a>,
    ) -> Pin<Box<dyn Future<Output = Result<PlacementResult, PlacementError>> + Send + 'a>>;
}
