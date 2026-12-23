use std::time::Duration;

use super::ApiError;
use crate::three_mf::{Limits, Manifest};

pub(super) async fn within<T>(
    budget: Duration,
    operation: &'static str,
    work: impl Future<Output = Result<T, ApiError>>,
) -> Result<T, ApiError> {
    tokio::time::timeout(budget, work)
        .await
        .map_err(ApiError::storage_cause(operation))?
}

pub(super) fn check_original_size(size: u64) -> Result<(), ApiError> {
    // Projects' managed references and legacy byte evidence use signed sizes.
    if size == 0 || i64::try_from(size).is_err() {
        return Err(ApiError::storage("check copied original size"));
    }
    Ok(())
}

/// Bound work using uncompressed part sizes, including paths that reuse a blob.
pub(super) fn package_bytes(manifest: Option<&Manifest>, limits: Limits) -> Result<u64, ApiError> {
    let Some(manifest) = manifest else {
        return Ok(0);
    };
    let parts = manifest.parts();
    let invalid = || ApiError::storage("check copied package limits");
    if parts.len() > limits.entries {
        return Err(invalid());
    }
    let left = parts
        .iter()
        .try_fold(limits.expanded_bytes, |left, part| {
            left.checked_sub(part.size())
        })
        .ok_or_else(invalid)?;
    Ok(limits.expanded_bytes - left)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::api_error::STORAGE_UNAVAILABLE;

    #[test]
    fn impossible_declared_sizes_do_not_extend_a_copy_deadline() {
        let manifest = serde_json::from_value(serde_json::json!({
            "parts": [{"path":"3D/model.model", "digest":"ab".repeat(32), "size":u64::MAX}]
        }))
        .unwrap();
        assert_eq!(
            package_bytes(Some(&manifest), Limits::default()),
            Err(STORAGE_UNAVAILABLE)
        );
        assert_eq!(check_original_size(u64::MAX), Err(STORAGE_UNAVAILABLE));
    }
}
