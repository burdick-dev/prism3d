use prism3d_ai as ai;
use prism3d_identity::{error, sign_in};
use sqlx::PgPool;

mod app;
#[cfg(test)]
mod permission_tests;
mod printer_ports;
mod production_queue;
pub mod prusa;

pub use ai::Endpoints as AiEndpoints;
pub use ai::Reach as AiReach;
pub use ai::SettingsKey;
pub use app::AppState;
pub use app::router;
pub use printer_ports::{printer_authority, printer_ports};
use printer_service as printers;
use printer_service::jpeg;
use printer_service::numbers;
pub use printers::BambuTrust;
pub use printers::Cameras;
pub use printers::Changes;
pub use printers::Sessions;
pub use printers::resume;
pub use printers::run_timelapses;
pub use prism3d_home_assistant::HomeAssistantMonitor;
pub use prism3d_host::web_root;
pub use production_queue::production_queue;
pub use sign_in::Provider;
pub use sign_in::Secrets;
pub use sign_in::permissions;
pub use sign_in::public_origin;
pub use sign_in::read_providers;
pub use sign_in::read_providers_file;
pub use sign_in::session_cookie;
pub use sign_in::setup_code;

/// Protocol logs can include raw handshake headers, SDP, ICE credentials,
/// media and complete RTSP URLs echoed by cameras (even at warning level).
/// Keep them out even when RUST_LOG requests protocol tracing.
pub fn safe_log_target(metadata: &tracing::Metadata<'_>) -> bool {
    let target = metadata.target();
    !target.starts_with("tungstenite::protocol")
        && !target.starts_with("tungstenite::handshake")
        && !target.starts_with("rtc::")
        && !target.starts_with("rtc_")
        && !target.starts_with("retina::")
}

/// The workshop settings key also protects Prusa grants.
pub async fn checked_settings_key(
    pool: &PgPool,
    key: Option<SettingsKey>,
    replace: bool,
) -> Result<Option<SettingsKey>, sqlx::Error> {
    ai::key_check::checked_with(pool, key, replace, prusa::approve_key_change).await
}

/// Applies pending SQL migrations. A failure here must stop startup.
pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    let mut connection = pool.acquire().await?;
    connection.close_on_drop();
    sqlx::raw_sql(include_str!("workshop_database.sql"))
        .execute(&mut *connection)
        .await?;
    sqlx::migrate!().run(&mut *connection).await
}

#[cfg(test)]
mod tests {
    /// Two branches can each take the next migration number. A workshop that applied one of
    /// them would then refuse to start, so no number is used twice.
    #[test]
    fn every_migration_has_its_own_number() {
        let migrator = sqlx::migrate!();
        let mut versions: Vec<i64> = migrator.iter().map(|migration| migration.version).collect();
        let count = versions.len();
        versions.sort_unstable();
        versions.dedup();
        assert_eq!(versions.len(), count, "two migrations share a number");
    }
}
