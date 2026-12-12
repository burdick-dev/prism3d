//! The printer service's Home Assistant connection and device catalogue. No device commands.

mod client;
mod climate_readings;
mod devices;
mod http;
mod power;
mod store;

pub(crate) use climate_readings::routes as climate_routes;
pub(crate) use http::routes;
