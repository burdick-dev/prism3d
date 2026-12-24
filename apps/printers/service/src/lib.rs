//! Machines implementation. The release supplies deployment inputs and ports;
//! this library owns equipment sessions, workers and routes, not the listener.

use axum::Router;
use prism3d_http as error;

mod app;
mod camera_preferences;
#[doc(hidden)] // The bundled Prusa stores are also Machines stores.
pub mod database;
mod display_preference;
mod filament_catalog;
mod home_assistant;
pub mod jpeg;
pub mod material_readings;
pub mod numbers;
pub mod permissions;
mod postgres;
mod printers;
mod profile_preferences;
#[cfg(test)]
mod startup_tests;
#[cfg(test)]
mod test_database;

pub use app::{Equipment, Ports, Runtime};
pub use camera_preferences::valid_camera_frame_rate;
pub use filament_catalog::Catalog;
pub use home_assistant::{
    PowerCheck, PowerConnection, PowerDecision, PowerHoldError, PowerProvider, PowerSource,
    SourceConfiguration, power_source_bindings,
};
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

/// Apply Machines migrations before starting sessions or serving routes.
///
/// # Errors
/// Returns the migration error if the Machines database is unavailable or its
/// migration history does not match.
pub async fn migrate(pool: &sqlx::PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    let mut connection = pool.acquire().await?;
    // Do not return a failed migrator's PostgreSQL advisory lock to the pool.
    connection.close_on_drop();
    database::POSTGRES.run(&mut *connection).await
}
