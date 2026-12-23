//! The Home Assistant device registry and WebSocket protocol. The caller
//! supplies its provider connection; human access and durable bindings live outside.

pub mod client;
pub mod devices;

/// Provider failures are shared by the wire client and release adapters.
#[derive(Clone, Copy, Debug)]
pub enum Error {
    Rejected,
    RefusedUpgrade,
    Unreachable,
    HeartbeatTimedOut,
    UnexpectedReply,
}

impl Error {
    /// A public-safe description; no address, credential or provider payload.
    #[must_use]
    pub fn reason(self) -> &'static str {
        match self {
            Self::Rejected => "Home Assistant rejected the access token.",
            Self::RefusedUpgrade => "Home Assistant refused the WebSocket connection.",
            Self::Unreachable => "Home Assistant could not be reached.",
            Self::HeartbeatTimedOut => "Home Assistant did not answer the heartbeat.",
            Self::UnexpectedReply => "Home Assistant could not provide the requested data.",
        }
    }

    /// Whether an automatic check should try again without configuration changes.
    #[must_use]
    pub fn can_retry(self) -> bool {
        matches!(self, Self::Unreachable | Self::HeartbeatTimedOut)
    }
}

#[cfg(test)]
mod tests {
    use super::Error;

    #[test]
    fn only_transport_outages_retry_without_an_operator_change() {
        assert!(Error::Unreachable.can_retry());
        assert!(Error::HeartbeatTimedOut.can_retry());
        assert!(!Error::Rejected.can_retry());
        assert!(!Error::RefusedUpgrade.can_retry());
        assert!(!Error::UnexpectedReply.can_retry());
    }
}
