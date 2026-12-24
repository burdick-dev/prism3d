//! Owner boundaries that remain independent of any Production workflow.
mod common;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "production/artifacts.rs"]
mod artifacts;
#[path = "production/transfer.rs"]
mod transfer;
