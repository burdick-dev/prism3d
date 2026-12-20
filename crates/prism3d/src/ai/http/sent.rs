//! What a provider form sent, checked against the rules: its address, its key, sealed for the
//! connection it is saved as, and whom the connection belongs to.

use uuid::Uuid;

use super::NO_SETTINGS_KEY;
use super::refused;
use super::sent_key;
use crate::ai::check;
use crate::ai::check::Target;
use crate::ai::provider;
use crate::ai::provider::Kind;
use crate::ai::store;
use crate::ai::store::Saved;
use crate::ai::store::Writing;
use crate::ai::vault::Bound;
use crate::app::AppState;
use crate::error::ApiError;
use crate::error::ApiResult;

/// What a form sent, with the provider's kind.
pub(super) struct Sent<'a> {
    pub kind: Kind,
    pub address: Option<&'a str>,
    pub confirmed_host: Option<&'a str>,
    pub key: Option<&'a str>,
}

/// A form whose kind and address met the rules.
pub(super) struct Checked {
    pub kind: Kind,
    pub address: Option<provider::Address>,
}

impl Checked {
    pub fn of(sent: &Sent<'_>) -> ApiResult<Self> {
        let address =
            provider::address_for(sent.kind, sent.address, sent.confirmed_host).map_err(refused)?;
        Ok(Self {
            kind: sent.kind,
            address,
        })
    }

    /// Whom the connection belongs to: the workshop, for a confirmed local service with no key,
    /// else `profile`.
    pub fn owner(&self, profile: Uuid, keyed: bool) -> Option<Uuid> {
        (!self.shared(keyed)).then_some(profile)
    }

    /// Whether the connection would be the workshop's: a confirmed local service with no key.
    pub fn shared(&self, keyed: bool) -> bool {
        let confirmed = self
            .address
            .as_ref()
            .and_then(|address| address.confirmed.as_deref());
        store::for_workshop(self.kind, confirmed, keyed)
    }

    pub fn url(&self) -> Option<&str> {
        self.address.as_ref().map(|address| address.url.as_str())
    }

    pub fn target(&self) -> Target<'_> {
        Target {
            kind: self.kind,
            address: self
                .address
                .as_ref()
                .map(|address| (address.url.as_str(), address.confirmed.is_some())),
        }
    }

    pub fn writing<'a>(&'a self, state: &'a AppState, sealed: Option<&'a [u8]>) -> Writing<'a> {
        Writing {
            owner: None,
            kind: self.kind,
            address: self.url(),
            confirmed_host: self
                .address
                .as_ref()
                .and_then(|address| address.confirmed.as_deref()),
            sealed_key: sealed,
            sealed_by: sealed.and(state.settings_key.as_deref()),
            keeps_key: false,
        }
    }
}

/// The key an edit is checked with: the saved one when it keeps it, else the one it sent.
pub(super) fn edit_key(
    state: &AppState,
    current: &Saved,
    sent: &Sent<'_>,
    keeps_key: bool,
) -> ApiResult<Option<String>> {
    if keeps_key {
        check::saved_key(state, current)
    } else {
        new_key(sent)
    }
}

/// The form's new key, as the provider is sent it; none when it sent none.
pub(super) fn new_key(sent: &Sent<'_>) -> ApiResult<Option<String>> {
    sent_key(sent.key)
        .map(provider::key)
        .transpose()
        .map_err(refused)
}

/// The form's new key, sealed for the connection `bound`; none when it sent none.
pub(super) fn sealed(
    state: &AppState,
    bound: Bound,
    sent: &Sent<'_>,
) -> ApiResult<Option<Vec<u8>>> {
    sent_key(sent.key)
        .map(|new| seal(state, bound, new))
        .transpose()
}

pub(super) fn seal(state: &AppState, bound: Bound, new: &str) -> ApiResult<Vec<u8>> {
    let key = provider::key(new).map_err(refused)?;
    let vault = state
        .settings_key
        .as_ref()
        .ok_or(ApiError::Conflict(NO_SETTINGS_KEY))?;
    vault.seal(bound, &key).ok_or_else(|| {
        tracing::error!("sealing an AI provider key failed");
        ApiError::Internal
    })
}
