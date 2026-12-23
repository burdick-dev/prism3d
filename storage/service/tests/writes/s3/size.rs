use prism3d_contracts::storage::objects_v1::{
    ByteStream, Content, LocationId, Operation, WriteRequest,
};
use prism3d_storage::registry::LocalRegistry;
use sha2::{Digest, Sha256};

use super::super::common::Fixture;
use super::*;

const FIVE_GIB: u64 = 5 * 1024 * 1024 * 1024;
const OPAQUE_BYTES: u64 = 64 * 1024 * 1024 + 1;

async fn registry(fixture: &Fixture, bucket: &BucketFixture) -> (LocalRegistry, LocationId) {
    let registry = fixture
        .connect()
        .await
        .with_s3(bucket.deployment_with_budget(DEPLOYMENT_KEY, &bucket.name, FIVE_GIB + 1));
    let (issuer, audience) = bind_caller_audience();
    let caller = issuer.issue(prism3d_contracts::host::identity_v1::ProfileId::from(
        Uuid::new_v4(),
    ));
    let location = registry
        .admin(&Host(audience))
        .enroll_bucket(&caller, DEPLOYMENT_SLOT, "Dedicated", bucket.credentials())
        .await
        .unwrap();
    (registry, location.id)
}

#[tokio::test]
async fn single_put_limit_is_independent_of_the_bucket_budget_and_leaves_no_charge() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (registry, location) = registry(&fixture, &bucket).await;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let mut large = request(location, b"");
        large.content.bytes = FIVE_GIB + 1;
        assert_eq!(
            objects.reserve(&grant, large).await,
            Err(StorageError::Capacity)
        );
        assert_eq!(
            objects.write_status(&grant, large.id).await,
            Err(StorageError::Missing)
        );

        // The exact boundary needs no scratch on reserve; an attempted stage
        // would still require allocating space on the actual scratch volume.
        large.content.bytes = FIVE_GIB;
        assert_eq!(
            objects.reserve(&grant, large).await,
            Ok(WriteStatus::Reserved)
        );
    })
    .await;
}

struct Opaque(u64);

impl ByteStream for Opaque {
    fn read<'a>(&'a mut self, output: &'a mut [u8]) -> Operation<'a, usize> {
        Box::pin(async move {
            let count = usize::try_from(self.0).unwrap().min(output.len());
            output[..count].fill(0x91);
            if count != 0 && count as u64 == self.0 {
                output[count - 1] = 0xff;
            }
            self.0 -= count as u64;
            Ok(count)
        })
    }
}

fn opaque_digest() -> [u8; 32] {
    let mut hash = Sha256::new();
    let block = [0x91; 64 * 1024];
    for _ in 0..1024 {
        hash.update(block);
    }
    hash.update([0xff]);
    hash.finalize().into()
}

async fn assert_opaque(reader: &mut dyn ByteStream) {
    let mut buffer = vec![0; 64 * 1024];
    let mut remaining = OPAQUE_BYTES;
    while remaining > 0 {
        let count = reader.read(&mut buffer).await.unwrap();
        assert!(count > 0);
        remaining -= count as u64;
        let expected = if remaining == 0 { 0xff } else { 0x91 };
        assert!(buffer[..count - 1].iter().all(|&byte| byte == 0x91));
        assert_eq!(buffer[count - 1], expected);
    }
    assert_eq!(reader.read(&mut buffer).await.unwrap(), 0);
}

#[tokio::test]
async fn opaque_payload_above_the_old_cap_is_published_and_read_back_exactly() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let (registry, location) = registry(&fixture, &bucket).await;
        let (grant, access) = bind_owner(Uuid::new_v4().into());
        let objects = registry.objects(access);
        let write = WriteRequest {
            content: Content {
                bytes: OPAQUE_BYTES,
                sha256: opaque_digest(),
            },
            ..request(location, b"")
        };
        objects.reserve(&grant, write).await.unwrap();
        objects
            .stage(&grant, write.id, &mut Opaque(OPAQUE_BYTES))
            .await
            .unwrap();
        objects.verify(&grant, write.id).await.unwrap();
        let reference = objects.publish(&grant, write.id).await.unwrap();
        assert_eq!(reference.content, write.content);
        let range = ByteRange {
            offset: 0,
            length: OPAQUE_BYTES,
        };
        let mut reader = objects.open_range(&grant, reference, range).await.unwrap();
        assert_opaque(reader.as_mut()).await;
    })
    .await;
}
