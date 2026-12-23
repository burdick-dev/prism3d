//! Machines implementation. The release supplies deployment inputs and ports;
//! this library owns equipment sessions, workers and routes, not the listener.

use axum::Router;
use prism3d_http as error;

mod app;
mod camera_preferences;
mod display_preference;
mod filament_catalog;
mod home_assistant;
pub mod jpeg;
pub mod material_readings;
pub mod numbers;
pub mod permissions;
mod printers;
mod profile_preferences;
#[cfg(test)]
mod startup_tests;

pub use app::{Equipment, Ports, Runtime};
pub use camera_preferences::valid_camera_frame_rate;
pub use filament_catalog::Catalog;
pub use home_assistant::{PowerConnection, PowerProvider, PowerSource, SourceConfiguration};
pub use printers::print_records::RecordedPrints;
pub use printers::usage::UsageFeed;
pub use printers::{
    BambuTrust, BuddyTargets, Cameras, Changes, MaterialsPort, NewPrinter, PlacementPort, Protocol,
    Sessions, buddy_camera_routes, lock_idle, reported_hardware, resume, run_timelapses, transfer,
    u1,
};
#[cfg(unix)]
pub use printers::{PlateAdvisory, PlateProbe};

/// Register the two fleet preferences. Both require a current profile even
/// when guests can monitor the workshop.
fn profile_preference_routes() -> Router<app::AppState> {
    display_preference::routes().merge(camera_preferences::routes())
}

#[cfg(test)]
async fn migrate(pool: &sqlx::PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    // The tests use the deployed schema without linking the release binary.
    sqlx::migrate!("../../../crates/prism3d/migrations")
        .run(pool)
        .await
}
