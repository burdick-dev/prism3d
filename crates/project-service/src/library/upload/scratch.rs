//! Admission follows free space on the actual spool filesystem, not a file
//! size policy. This is a pressure check, not a reservation against other
//! processes; all writes must still handle disk errors.

use tokio::fs::File;
use tokio::io::AsyncWriteExt;

use super::{ApiError, Field, StdFile, multipart_failed};
use crate::library::{CONCURRENT_TRANSFERS, storage};

#[derive(Default)]
pub(in crate::library) struct Scratch {
    available: u64,
    received: u64,
    fields: usize,
}

impl Scratch {
    fn charge(&mut self, bytes: u64) -> Result<(), ApiError> {
        // The upload remains live while its gzip envelope is staged. Allow
        // the other transfer slots to stage just as much at the same time.
        let remaining = self.available.saturating_sub(bytes);
        let total = self.received + bytes;
        if remaining / (CONCURRENT_TRANSFERS as u64) < storage::compressed_limit(total, self.fields)
        {
            return Err(ApiError::local("reserve upload staging space"));
        }
        self.available = remaining;
        self.received = total;
        Ok(())
    }

    pub(in crate::library) async fn spool(
        &mut self,
        mut field: Field<'_>,
    ) -> Result<StdFile, ApiError> {
        let file = tokio::task::spawn_blocking(tempfile::tempfile)
            .await
            .map_err(|_| ApiError::local("create upload temp file"))?
            .map_err(|_| ApiError::local("create upload temp file"))?;
        let mut file = File::from_std(file);
        self.fields += 1;
        let mut until_probe = 0;
        while let Some(chunk) = field.chunk().await.map_err(multipart_failed)? {
            // An empty field still goes through receipt and format checks,
            // but it has no bytes to write against a capacity sample.
            if chunk.is_empty() {
                continue;
            }
            if chunk.len() > until_probe {
                (file, self.available) = probe(file).await?;
                until_probe = 1024 * 1024;
            }
            self.charge(chunk.len() as u64)?;
            file.write_all(&chunk)
                .await
                .map_err(|_| ApiError::local("spool upload"))?;
            until_probe = until_probe.saturating_sub(chunk.len());
        }
        file.flush()
            .await
            .map_err(|_| ApiError::local("flush upload"))?;
        Ok(file.into_std().await)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
async fn probe(mut file: File) -> Result<(File, u64), ApiError> {
    let failure = || ApiError::local("check upload scratch capacity");
    file.flush().await.map_err(|_| failure())?;
    tokio::task::spawn_blocking(move || {
        let stat = rustix::fs::fstatvfs(&file).map_err(|_| failure())?;
        Ok((file, stat.f_bavail.saturating_mul(stat.f_frsize)))
    })
    .await
    .map_err(|_| failure())?
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
async fn probe(file: File) -> Result<(File, u64), ApiError> {
    Ok((file, u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;

    #[test]
    fn scratch_accounts_for_staging_across_fields_and_other_transfers() {
        let mut scratch = Scratch {
            available: 12 * 1024 * 1024,
            fields: 1,
            ..Scratch::default()
        };
        assert!(scratch.charge(2 * 1024 * 1024).is_ok());
        scratch.fields += 1;
        // The second field alone fits, but its staged copy and the first
        // field's staged copy would consume the other transfer's share.
        let rejected = scratch.charge(2 * 1024 * 1024);
        assert_eq!(rejected.unwrap_err().0, StatusCode::SERVICE_UNAVAILABLE);
        scratch.available = 4 * 1024 * 1024 * 1024;
        assert!(scratch.charge(600 * 1024 * 1024).is_ok());
    }
}
