//! Host execution of the existing Filament invoice task. Not a provider API.

use std::any::Any;
use std::future::Future;
use std::pin::Pin;

use crate::binding::Binding;
use crate::host::identity_v1::{
    Caller, CallerAudience, CallerIssuer, IdentityError, bind_caller_audience,
};

/// Version of the in-process interface.
pub const VERSION: u16 = 1;

/// The invoice upload limit, including scans and PDFs with pictures.
pub const MAX_INVOICE_BYTES: usize = 16 * 1024 * 1024;

/// One request's borrowed invoice, without a filename, provider, or owner selector.
pub struct InvoiceDocument<'a>(&'a [u8]);

impl<'a> InvoiceDocument<'a> {
    /// Bound the upload before invoking Host. Host still validates file format
    /// and conversion limits before sending any content to a provider.
    ///
    /// # Errors
    /// Refuses an empty or oversized document.
    pub fn new(bytes: &'a [u8]) -> Result<Self, InvoiceDocumentError> {
        if bytes.is_empty() {
            Err(InvoiceDocumentError::Empty)
        } else if bytes.len() > MAX_INVOICE_BYTES {
            Err(InvoiceDocumentError::TooLarge)
        } else {
            Ok(Self(bytes))
        }
    }

    /// View the bounded upload for this request only.
    #[must_use]
    pub fn bytes(&self) -> &'a [u8] {
        self.0
    }
}

/// An upload refused locally without reaching a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvoiceDocumentError {
    #[error("the invoice is empty")]
    Empty,
    #[error("the invoice exceeds the upload limit")]
    TooLarge,
}

/// Which one of the caller's current model choices to try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvoiceModel {
    Preferred,
    Backup,
}

/// A model's bounded, untrusted findings. Not a reviewed or accepted purchase.
/// Intentionally does not implement `Debug`: these fields can contain private data.
pub struct InvoiceFindings {
    pub seller: Option<String>,
    pub order_number: Option<String>,
    pub order_date: Option<String>,
    pub invoice_date: Option<String>,
    pub currency: Option<String>,
    pub lines: Vec<InvoiceLine>,
}

/// Candidate invoice line fields for Filament to verify.
pub struct InvoiceLine {
    pub name: String,
    pub detail: Option<String>,
    pub sku: Option<String>,
    pub quantity: Option<f64>,
    /// Untrusted decimal text, preserving the amount without a floating point conversion.
    pub total: Option<String>,
    pub gift: bool,
    pub filament: Option<FilamentHint>,
}

/// Untrusted hints for Filament's catalog matching, never a selected spool.
pub struct FilamentHint {
    pub brand: Option<String>,
    pub product: Option<String>,
    pub color: Option<String>,
    pub code: Option<String>,
    pub bought_as: Option<FilamentPackaging>,
    /// Untrusted decimal text describing a weight in grams.
    pub net_grams: Option<String>,
    pub pack: Option<f64>,
    pub bundle: bool,
}

/// How a model suggests the filament was packaged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilamentPackaging {
    Spool,
    Cardboard,
    Refill,
}

/// One completed model attempt or a verified absence of configuration.
pub enum InvoiceReading {
    /// A purchase with at least one reviewable line. Filament still validates
    /// the findings, matches catalog entries, and requires human review.
    Found(InvoiceFindings),
    /// A model response with no purchase. Do not offer automatic backup.
    NoPurchase,
    /// A purchase with no reviewable items. Do not offer automatic backup.
    NoItems,
    /// No connection visible to this profile. Other profiles aren't counted.
    NoProvider,
    /// The requested role no longer has an eligible model choice.
    NoModel,
}

/// A backup is a hint to make another authorized request, not a reservation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupChoice {
    NotAvailable,
    Configured,
}

/// A sanitized category for a failed attempt, without provider diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvoiceModelFailure {
    /// Provider stopped responding, was unreachable or returned an upstream error.
    ProviderUnavailable,
    /// Missing or rejected key, subscription, or permission at the provider.
    ProviderAccess,
    /// The selected model refused this kind of document.
    DocumentRejected,
    /// The provider reply could not be interpreted as findings.
    InvalidReply,
}

/// Failures that cannot be treated as healthy absence of setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum InvoiceAiError {
    #[error("the caller has no access to the invoice task")]
    Forbidden,
    #[error(transparent)]
    Identity(#[from] IdentityError),
    #[error("the host cannot verify invoice configuration")]
    Unavailable,
    #[error("the invoice format is not supported")]
    UnsupportedDocument,
    #[error("the invoice could not be read")]
    UnreadableDocument,
    #[error("the selected model did not read the invoice: {reason:?}")]
    Model {
        reason: InvoiceModelFailure,
        backup: BackupChoice,
    },
}

/// Process-local permission to invoke this one AI task, not to manage providers.
///
/// ```compile_fail
/// use prism3d_contracts::host::ai_v1::InvoiceAiAccess;
/// use prism3d_contracts::host::identity_v1::{Caller, ProfileId};
/// fn use_profile_as_grant(access: &InvoiceAiAccess, profile: ProfileId, caller: &Caller) {
///     let _ = access.evidence::<ProfileId>(&profile, caller);
/// }
/// ```
pub struct InvoiceAiGrant(Binding);

/// Host's verifier of both the feature registration and its caller audience.
pub struct InvoiceAiAccess {
    feature: Binding,
    audience: CallerAudience,
}

/// Bind an installed invoice consumer to Host AI. Give the grant to the
/// consumer, the verifier to the Host adapter and the issuer to trusted ingress.
#[must_use]
pub fn bind_invoice_ai() -> (InvoiceAiGrant, InvoiceAiAccess, CallerIssuer) {
    let feature = Binding::new();
    let (issuer, audience) = bind_caller_audience();
    (
        InvoiceAiGrant(feature.clone()),
        InvoiceAiAccess { feature, audience },
        issuer,
    )
}

impl InvoiceAiAccess {
    /// Verify the feature grant and extract Host-private admission evidence for
    /// this audience. This does not check whether that evidence is still valid.
    ///
    /// # Errors
    /// Returns `Forbidden` for another feature binding or an identity error
    /// for the wrong caller audience or evidence type.
    pub fn evidence<'a, T: Any>(
        &self,
        grant: &InvoiceAiGrant,
        caller: &'a Caller,
    ) -> Result<&'a T, InvoiceAiError> {
        if !self.feature.matches(&grant.0) {
            return Err(InvoiceAiError::Forbidden);
        }
        Ok(self.audience.evidence(caller)?)
    }
}

/// A Host-owned model request for an authorized signed-in profile.
pub trait InvoiceAi: Send + Sync {
    /// Try only the requested role on the caller's own authorized connection
    /// or on a confirmed, credential-free local workshop connection. Check the
    /// feature and current admission before disclosing configuration. Recheck
    /// admission and the exact choice before sending and before releasing results.
    /// A preferred failure can suggest only the same profile's current backup;
    /// a backup failure cannot suggest another backup. No background replay,
    /// provider management, saved credential, address, or raw provider response.
    ///
    /// # Errors
    /// Rejects invalid proofs, unverifiable Host state, refused documents and
    /// failed model attempts. No error authorizes switching profile or provider.
    fn read_invoice<'a>(
        &'a self,
        grant: &'a InvoiceAiGrant,
        caller: &'a Caller,
        model: InvoiceModel,
        document: InvoiceDocument<'a>,
    ) -> Pin<Box<dyn Future<Output = Result<InvoiceReading, InvoiceAiError>> + Send + 'a>>;
}
