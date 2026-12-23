use std::collections::BTreeSet;

use aws_sdk_s3::config::retry::RetryConfig;
use futures_util::future::join_all;

use super::{ApiError, BlobKey, Bucket, object_key};

const PARALLEL: usize = 8;

impl Bucket {
    /// Wait for every request that was sent, and send no more after a failure.
    /// S3 reports success for an object that is already gone.
    pub(in crate::library::storage) async fn delete(
        &self,
        keys: BTreeSet<BlobKey>,
    ) -> Result<(), ApiError> {
        let keys: Vec<_> = keys.into_iter().collect();
        for group in keys.chunks(PARALLEL) {
            let results = join_all(group.iter().map(|key| self.delete_blob(*key))).await;
            if results.contains(&false) {
                return Err(ApiError::storage("delete unused parts"));
            }
        }
        Ok(())
    }

    async fn delete_blob(&self, key: BlobKey) -> bool {
        // A retry could reach a file stored again after the first attempt.
        self.client
            .delete_object()
            .bucket(&self.name)
            .key(object_key(key))
            .customize()
            .config_override(aws_sdk_s3::Config::builder().retry_config(RetryConfig::disabled()))
            .send()
            .await
            .is_ok()
    }
}
