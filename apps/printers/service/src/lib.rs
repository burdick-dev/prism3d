//! Routes owned by Printers. The release supplies the current identity and
//! mounts the routes; this library doesn't start a listener or run migrations.

use axum::Router;
use prism3d_identity::Host;

mod camera_preferences;
mod display_preference;
mod profile_preferences;

pub use camera_preferences::valid_camera_frame_rate;

/// Register the two fleet preferences. Both require a current profile even
/// when guests can monitor the workshop.
pub fn profile_preference_routes(host: Host) -> Router {
    display_preference::routes()
        .merge(camera_preferences::routes())
        .with_state(host)
}
