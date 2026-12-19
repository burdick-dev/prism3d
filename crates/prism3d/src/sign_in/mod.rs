//! Signing in with passkeys or configured identity providers, and the settings that control it.

mod cookie;
mod device_codes;
mod devices;
mod flow;
mod jwks;
mod login;
mod passkey_codes;
mod passkey_store;
mod passkeys;
mod people;
mod policy;
mod preset;
mod profiles;
mod provider;
mod provider_file;
mod relying_party;
mod rules;
mod session;
mod settings_api;

pub use cookie::session_cookie;
pub use devices::routes as device_routes;
pub use login::routes as login_routes;
pub use passkeys::routes as passkey_routes;
pub use people::routes as people_routes;
pub use profiles::setup_code;
pub use provider::Provider;
pub use provider::public_origin;
pub use provider_file::Secrets;
pub use provider_file::read_providers;
pub use provider_file::read_providers_file;
pub use session::admitted;
pub(crate) use session::current_profile;
pub use session::routes as session_routes;
pub use settings_api::routes as settings_routes;
