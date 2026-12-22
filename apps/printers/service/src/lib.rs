//! Printer read models and profile preference routes. The release supplies
//! the catalog path and current identity. This library doesn't start a
//! listener or run migrations.

use axum::Router;
use prism3d_identity::Host;

mod camera_preferences;
mod display_preference;
mod filament_catalog;
pub mod material_readings;
mod profile_preferences;

pub use camera_preferences::valid_camera_frame_rate;
pub use filament_catalog::Catalog;

/// Register the two fleet preferences. Both require a current profile even
/// when guests can monitor the workshop.
pub fn profile_preference_routes(host: Host) -> Router {
    display_preference::routes()
        .merge(camera_preferences::routes())
        .with_state(host)
}
