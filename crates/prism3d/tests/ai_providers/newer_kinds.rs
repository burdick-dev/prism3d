//! A provider or model choice of a kind a newer Prism3D added is passed over, so this version keeps
//! reading the rest while both run during an upgrade.

use reqwest::StatusCode;
use serde_json::json;

use crate::KEY;
use crate::Workshop;
use crate::anthropic;
use crate::common;
use crate::settings_key;

/// Lets the tables hold a kind this version does not know, as a newer migration would.
const NEWER: &str = "
    alter table ai_providers drop constraint ai_providers_kind_check;
    insert into ai_providers (id, kind, sealed_key, owner_id)
        select '00000000-0000-0000-0000-00000000beef', 'later', '\\x00', profile_id
        from ai_model_choices;
    insert into ai_model_choices (profile_id, feature, role, provider_id, model)
        select profile_id, feature, 'backup', '00000000-0000-0000-0000-00000000beef', 'later-1'
        from ai_model_choices;
";

#[tokio::test]
async fn a_kind_a_newer_version_added_is_passed_over() {
    let db = common::database().await;
    let workshop = Workshop::new(&db, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let (_, claude) = workshop.add(&ada, anthropic(Some(KEY))).await;
    let preferred = json!({ "provider": claude["id"], "model": "claude-sonnet-5-5" });
    let (status, _) = workshop
        .invoice_models(&ada, Some(json!({ "preferred": preferred })))
        .await;
    assert_eq!(status, StatusCode::OK);
    sqlx::raw_sql(NEWER)
        .execute(&db.host_pool)
        .await
        .expect("add a newer kind");

    assert_eq!(workshop.listed(&ada).await, vec![claude.clone()]);
    let (status, chosen) = workshop.invoice_models(&ada, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(chosen["preferred"]["model"], "claude-sonnet-5-5");
    assert_eq!(chosen["backup"], json!(null));
    // A change to the preferred model leaves the backup on the newer kind alone.
    let other = json!({ "provider": claude["id"], "model": "claude-haiku-5-5" });
    let (status, _) = workshop
        .invoice_models(&ada, Some(json!({ "preferred": other })))
        .await;
    assert_eq!(status, StatusCode::OK);
    let kept: Vec<String> = sqlx::query_scalar("select model from ai_model_choices order by role")
        .fetch_all(&db.host_pool)
        .await
        .expect("read choices");
    assert_eq!(kept, ["later-1", "claude-haiku-5-5"]);
    let later = json!("00000000-0000-0000-0000-00000000beef");
    assert_eq!(
        workshop.offered(&ada, &later).await.0,
        StatusCode::NOT_FOUND
    );
    let (status, _) = workshop.change(&ada, &later, anthropic(Some(KEY))).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
