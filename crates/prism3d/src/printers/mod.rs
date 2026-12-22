//! Printers: their connections, what they report, how they are stored, and their API.

mod access;
mod bambu;
mod camera;
mod camera_preferences;
mod changes;
mod controls;
mod display_preference;
mod drying;
mod errors;
mod events;
mod fans;
mod filaments;
mod finish_photo;
mod hardware;
mod history;
mod http;
mod inputs;
mod job_records;
mod jobs;
mod models;
mod moonraker;
mod motion;
mod nozzle_cache;
mod overlays;
mod pictures;
mod plate;
mod plate_check;
mod plate_image;
mod positions;
mod profile_preferences;
mod protocol;
mod prusalink;
mod recording;
mod recovery;
mod session;
mod status;
mod store;
mod temperatures;
mod timelapses;
mod usage;
mod view;
mod workshop_fallback;

pub(crate) use access::authorize;
pub use bambu::tls::BambuTrust;
pub use camera::Cameras;
pub(crate) use camera::buddy_camera_routes;
pub use changes::Changes;
pub use filaments::Catalog;
pub(crate) use hardware::reported_hardware;
pub use http::routes;
pub use models::Model;
pub(crate) use overlays::routes as overlay_routes;
#[cfg(unix)]
pub use plate_check::PlateAdvisory;
#[cfg(unix)]
pub(crate) use plate_check::Probe as PlateProbe;
pub(crate) use profile_preferences::routes as profile_preference_routes;
pub use protocol::Control;
pub use protocol::ControlError;
pub use protocol::Protocol;
pub use session::SendError;
pub use session::Sessions;
pub use session::resume;
pub(crate) use store::NewPrinter;
pub use store::Printer;
pub use store::list;
pub(crate) use store::lock_idle;
pub use timelapses::run_timelapses;
pub(crate) use workshop_fallback::workshop_fallback;

/// A printer identity must come from its configured origin. Never forward
/// printer credentials to a redirect destination or an environment proxy.
fn direct_client() -> Option<&'static reqwest::Client> {
    use std::sync::LazyLock;
    static DIRECT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
        reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .ok()
    });
    DIRECT.as_ref()
}
