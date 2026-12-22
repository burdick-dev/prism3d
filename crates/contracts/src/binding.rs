use std::sync::Arc;

/// Identity of a release-wired pair, not a credential accepted from outside Rust.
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
