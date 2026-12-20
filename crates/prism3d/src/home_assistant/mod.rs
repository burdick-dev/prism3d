//! The printer service's Home Assistant connection, device catalog, and bound power switches.

mod client;
mod climate_readings;
mod devices;
mod http;
mod monitor;
mod power;
mod store;

pub(crate) use climate_readings::routes as climate_routes;
pub(crate) use http::routes;
pub use monitor::HomeAssistantMonitor;
