//! Both server-side imports copy verified originals, never reconstructed ZIPs.
use std::time::Duration;

use crate::database::Transaction;
use uuid::Uuid;

use super::{ApiError, Lease, Library, STORAGE_TIMEOUT, StagedFile, settings, store, with_codec};
use crate::library::{
    cleanup, managed::transfer_timeout, original, storage::Backend, transfer, worker,
};

pub(super) async fn run<T>(
    managed: bool,
    operation: &'static str,
    copy: impl Future<Output = Result<T, ApiError>>,
) -> Result<Result<T, ApiError>, ApiError> {
    if managed {
        // Managed copies have separately bounded preparation, read, codec and
        // write phases. Do not clip them to the legacy whole-copy deadline.
        Ok(copy.await)
    } else {
        tokio::time::timeout(STORAGE_TIMEOUT, copy)
            .await
            .map_err(ApiError::storage_cause(operation))
    }
}

pub(super) async fn stage(
    tx: &mut Transaction<'_>,
    state: &Library,
    lease: &Lease,
    source: store::Revision,
    destination: Uuid,
) -> Result<StagedFile, ApiError> {
    let original = source
        .original
        .ok_or_else(|| {
            ApiError::invalid(
                "This revision has no retained original. A rebuilt package cannot replace it.",
            )
        })?
        .0;
    transfer::check_original_size(original.size)?;
    let limits = state.limits;
    let manifest = source.manifest.as_deref();
    let parts = transfer::package_bytes(manifest, limits)?;
    store::verify_manifest(manifest, source.manifest_sha256.as_deref())?;
    let backend = transfer::within(STORAGE_TIMEOUT, "reserve copy locations", async {
        settings::reserve(tx, source.location_id).await?;
        settings::reserve(tx, destination).await?;
        settings::backend(tx, state, source.location_id).await
    })
    .await?;
    // Managed download checks the exact content against Storage's live
    // reference and drains it to verified EOF within its two-pass budget.
    let staged = tx
        .during_io(async {
            let (file, bytes) = original::download(original, &backend, lease).await?;
            let decode = move || StagedFile::stage(file, source.file_name, limits);
            if matches!(backend, Backend::Managed(_)) {
                transfer::within(
                    decode_deadline(bytes, parts),
                    "process copied original",
                    async { worker::run(lease.clone(), "process copied original", decode).await? },
                )
                .await
            } else {
                with_codec(lease.clone(), decode).await
            }
        })
        .await?;
    store::verify_manifest(
        staged.parts.as_ref().map(|p| p.manifest()),
        source.manifest_sha256.as_deref(),
    )?;
    Ok(staged)
}

fn decode_deadline(original: u64, expanded: u64) -> Duration {
    // Local passes: read the original into the retained envelope and unpack
    // the package into part envelopes. Budget expansion independently.
    let input = transfer_timeout(original);
    if expanded == 0 {
        input
    } else {
        input + transfer_timeout(expanded)
    }
}

pub(super) async fn store(
    tx: &mut Transaction<'_>,
    state: &Library,
    destination: Uuid,
    staged: &StagedFile,
    backend: &Backend,
    lease: &Lease,
) -> Result<(), ApiError> {
    let budget = if matches!(backend, Backend::Managed(_)) {
        let manifest = staged.parts.as_ref().map(|parts| parts.manifest());
        store_deadline(staged.original.size, manifest)?
    } else {
        STORAGE_TIMEOUT
    };
    // A timeout or stale selection may roll back after writing bytes. Resume
    // the metadata transaction even if the I/O timed out, for receipt lookup.
    let pending = tx
        .during_io(transfer::within(
            budget,
            "store copied original and parts",
            async {
                let pending = cleanup::expect(&state.pool, destination, [staged]).await?;
                staged.store(backend, lease).await?;
                Ok(pending)
            },
        ))
        .await?;
    cleanup::stored(tx, pending).await
}

fn store_deadline(
    original: u64,
    manifest: Option<&crate::three_mf::Manifest>,
) -> Result<Duration, ApiError> {
    // Decode the envelope, stage to scratch, PUT, verify and read back on
    // publication. Parts have their own bytes; don't clip their time to the
    // single-object cap for a large original.
    let original = transfer_timeout(original) * 5;
    let Some(manifest) = manifest else {
        return Ok(original);
    };
    // Allow for serial Storage handshakes even when the parts are tiny.
    const PART_ROUND_TRIPS: Duration = Duration::from_secs(2);
    let parts = manifest.parts();
    let expanded = parts
        .iter()
        .fold(0_u64, |bytes, part| bytes.saturating_add(part.size()));
    let count =
        u32::try_from(parts.len()).map_err(ApiError::internal_cause("count copied parts"))?;
    Ok(original + transfer_timeout(expanded) * 5 + PART_ROUND_TRIPS * count)
}

#[cfg(test)]
mod tests {
    use std::future::pending;

    use tokio::time::{Instant, sleep};

    use super::*;
    use crate::library::api_error::STORAGE_UNAVAILABLE;

    async fn finish_after<T>(seconds: u64, output: T) -> Result<T, ApiError> {
        sleep(Duration::from_secs(seconds)).await;
        Ok(output)
    }

    #[tokio::test(start_paused = true)]
    async fn a_large_managed_copy_can_finish_each_phase_past_the_old_total_timeout() {
        let original = 4 * 1024 * 1024 * 1024;
        let start = Instant::now();
        let copy = async {
            transfer::within(
                decode_deadline(original, 0),
                "decode",
                finish_after(4_096, ()),
            )
            .await?;
            transfer::within(
                store_deadline(original, None)?,
                "store",
                finish_after(20_480, 42),
            )
            .await
        };
        assert_eq!(run(true, "copy", copy).await.unwrap(), Ok(42));
        assert_eq!(start.elapsed(), Duration::from_secs(24_576));
    }

    #[tokio::test(start_paused = true)]
    async fn a_compressed_package_gets_time_to_process_and_verify_its_expanded_parts() {
        let mib = 1024 * 1024;
        let original = 32 * mib;
        let package = 512 * mib;
        let manifest = serde_json::from_value(serde_json::json!({
            "parts": [{"path":"3D/model.model", "digest":"ab".repeat(32), "size":package}]
        }))
        .unwrap();
        let start = Instant::now();
        let copy = async {
            transfer::within(
                decode_deadline(original, package),
                "decode",
                finish_after(544, ()),
            )
            .await?;
            transfer::within(
                store_deadline(original, Some(&manifest))?,
                "store",
                finish_after(2_720, 42),
            )
            .await
        };
        assert_eq!(run(true, "copy", copy).await.unwrap(), Ok(42));
        assert_eq!(start.elapsed(), Duration::from_secs(3_264));
    }

    #[tokio::test(start_paused = true)]
    async fn a_legacy_copy_cannot_reset_its_three_minute_window_between_phases() {
        let start = Instant::now();
        let copy = async {
            sleep(Duration::from_secs(120)).await;
            sleep(Duration::from_secs(90)).await;
            Ok(())
        };
        assert_eq!(run(false, "copy", copy).await, Err(STORAGE_UNAVAILABLE));
        assert_eq!(start.elapsed(), Duration::from_secs(180));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stalled_managed_codec_times_out_even_with_a_large_original() {
        let start = Instant::now();
        let budget = decode_deadline(256 * 1024 * 1024, 0);
        let expired = transfer::within(budget, "decode", pending::<Result<(), ApiError>>()).await;
        assert_eq!(expired, Err(STORAGE_UNAVAILABLE));
        assert_eq!(start.elapsed(), Duration::from_secs(436));
    }
}
