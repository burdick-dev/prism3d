//! Why a provider was not reached goes to the log; the caller gets only [`Failure::Unreachable`].

use super::Failure;

/// A request that was not sent or not answered. Its address is left out of the log.
pub(super) fn request(error: reqwest::Error) -> Failure {
    tracing::debug!(error = %error.without_url(), "an AI provider was not reached");
    Failure::Unreachable
}

/// A host name that was not found.
pub(super) fn lookup(error: std::io::Error) -> Failure {
    tracing::debug!(%error, "an AI provider's host was not found");
    Failure::Unreachable
}
