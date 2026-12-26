use prism3d_storage::registry::settings::{Error, apply, read};
use serde_json::{Value, json};

use super::*;

#[tokio::test]
async fn bucket_admin_requires_an_approved_slot_and_retains_the_verified_pair_on_failure() {
    on_both_engines(async |fixture| {
        let bucket = BucketFixture::fresh().await;
        let registry = fixture.connect().await.with_s3(bucket.deployment(DEPLOYMENT_KEY, &bucket.name));
        let locations = Arc::new(registry).locations();
        let (issuer, audience) = bind_caller_audience();
        let caller = issuer.issue(ProfileId::from(Uuid::new_v4()));
        let host = Host(audience);
        let save = async |edit: Value| {
            apply(&locations, &host, &caller, serde_json::from_value(edit).unwrap()).await
        };
        let overview = async || {
            let report = read(&locations, &host, &caller).await.unwrap();
            let public = serde_json::to_value(report).unwrap();
            let serialized = public.to_string();
            assert!(!serialized.contains(&bucket.server.secret));
            assert!(!serialized.contains(&bucket.server.access));
            assert!(!serialized.contains(&bucket.server.endpoint));
            assert!(!serialized.contains(&bucket.name));
            public
        };
        let mut edit = json!({
            "action":"add_s3","name":"Remote","endpoint":bucket.server.endpoint,"bucket":"unknown",
            "region":REGION,"access_key_id":bucket.server.access,"secret_access_key":bucket.server.secret
        });
        assert_eq!(save(edit.clone()).await, Err(Error::Conflict));
        edit["bucket"] = json!(bucket.name);
        save(edit).await.unwrap();
        let saved = overview().await;
        assert_eq!(saved["can_add_s3"], true);
        let location = &saved["locations"][0];
        assert_eq!(location["health"], "available");
        assert_eq!(location["kind"], "s3");
        assert_eq!(location["capacity"]["free_bytes"], Value::Null);
        assert_eq!(location["capacity"]["deployment_limit_bytes"], "8192");
        let mut rotation = json!({
            "action":"rotate","id":location["id"],"revision":location["revision"],
            "access_key_id":bucket.server.access,"secret_access_key":"not-the-saved-key"
        });
        assert_eq!(save(rotation.clone()).await, Err(Error::Unavailable));
        assert_eq!(overview().await, saved);
        rotation["secret_access_key"] = json!(bucket.server.secret);
        save(rotation).await.unwrap();
        assert_ne!(overview().await["locations"][0]["revision"], location["revision"]);
        bucket.custody.0.store(true, Ordering::Release);
        let uncertain = overview().await;
        assert_eq!(uncertain["locations"][0]["health"], "unknown");
        assert_eq!(uncertain["locations"][0]["capacity"], Value::Null);
    }).await;
}
