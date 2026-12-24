//! Guard the boundary between the two owner databases before either is migrated.

use std::path::{Path, PathBuf};

use prism3d_host::{HostDatabaseConfig, HostPool};

use crate::{Settings, StartError};

/// Reject explicitly shared destinations before either owner's migrations run.
/// Each owner still verifies its own migration history when it connects.
///
/// # Errors
/// Returns [`StartError::SharedDatabase`] when both settings select the same database.
pub async fn check_host_database(
    host: &HostDatabaseConfig,
    filament_postgres_url: Option<&str>,
    filament_sqlite_path: &Path,
) -> Result<(), StartError> {
    let shared = match (host.postgres_url(), filament_postgres_url) {
        (Some(host), Some(filament)) => host == filament,
        (None, None) => same_sqlite_file(host.sqlite_path(), filament_sqlite_path).await,
        _ => false,
    };
    if shared {
        return Err(StartError::SharedDatabase);
    }
    Ok(())
}

async fn same_sqlite_file(host: &Path, filament: &Path) -> bool {
    if host == filament
        || matches!(
            tokio::join!(database_path(host), database_path(filament)),
            (Some(host), Some(filament)) if host == filament
        )
    {
        return true;
    }
    // Hard links have different resolved paths but the same database under two
    // different WAL sidecars. Refuse them before either owner opens a writer.
    #[cfg(unix)]
    if let (Ok(host), Ok(filament)) =
        tokio::join!(tokio::fs::metadata(host), tokio::fs::metadata(filament))
    {
        use std::os::unix::fs::MetadataExt;
        return (host.dev(), host.ino()) == (filament.dev(), filament.ino());
    }
    false
}

async fn database_path(path: &Path) -> Option<PathBuf> {
    if let Ok(existing) = tokio::fs::canonicalize(path).await {
        return Some(existing);
    }
    // For a new database only its directory exists. Resolving that directory
    // catches aliases such as a relative path and its absolute counterpart.
    let name = path.file_name()?;
    let parent = path.parent()?.as_os_str();
    let directory = if parent.is_empty() {
        Path::new(".")
    } else {
        Path::new(parent)
    };
    Some(tokio::fs::canonicalize(directory).await.ok()?.join(name))
}

pub(crate) async fn prepare_host(
    settings: &Settings,
    database: &HostDatabaseConfig,
) -> Result<HostPool, StartError> {
    let filament_url =
        (!settings.database_url.is_empty()).then_some(settings.database_url.as_str());
    check_host_database(database, filament_url, &settings.sqlite_path).await?;
    let host = database.connect().await.map_err(StartError::HostDatabase)?;
    prism3d_host::migrate(&host)
        .await
        .map_err(StartError::HostMigration)?;
    Ok(host)
}
