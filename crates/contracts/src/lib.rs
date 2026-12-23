//! In-process contracts, not persistence models or HTTP APIs.
//!
//! Use the explicit version modules. The Cargo package version is not the
//! version of any individual contract.

mod ids;

/// Host-owned caller identity and shared configuration.
pub mod host {
    pub mod configuration_v1;
    pub mod identity_v1;
}

// All versions use the same release-local notion of a bound pair.
mod binding {
    use std::sync::Arc;

    #[derive(Clone)]
    pub(crate) struct Binding(Arc<()>);

    impl Binding {
        pub(crate) fn new() -> Self {
            Self(Arc::new(()))
        }

        pub(crate) fn matches(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }
}

pub mod machines;

/// Workshop measurement submission, scoped history and ordered recovery.
pub mod observations {
    pub mod measurements_v1;
}

/// Projects-owned immutable input and retention.
pub mod projects {
    pub mod protected_input_v1;
}

/// Owner-scoped access to managed bytes.
pub mod storage {
    pub mod objects_v1;
}
