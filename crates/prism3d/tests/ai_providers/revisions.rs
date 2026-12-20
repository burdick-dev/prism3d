//! An edit names the provider as the form read it, so one made from an older read never undoes a
//! change it did not see.

use reqwest::Method;
use reqwest::StatusCode;
use serde_json::json;

use crate::KEY;
use crate::Workshop;
use crate::common;
use crate::settings_key;

const CHANGED: &str =
    "This provider was changed while you were editing it. Check it and save again.";

#[tokio::test]
async fn an_edit_from_an_older_read_changes_nothing() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let (_, keyed) = workshop.add(&ada, workshop.local("keyed", Some(KEY))).await;
    let read = workshop.revision(&keyed["id"]).await;
    let (status, _) = workshop
        .change(&ada, &keyed["id"], workshop.local("keyed", Some(KEY)))
        .await;
    assert_eq!(status, StatusCode::OK);
    let after = workshop.listed(&ada).await;

    let mut stale = workshop.local("open", None);
    stale["revision"] = read;
    let (status, refused) = workshop.change(&ada, &keyed["id"], stale).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "provider_changed");
    assert_eq!(refused["error"], CHANGED);
    assert_eq!(workshop.listed(&ada).await, after);
}

#[tokio::test]
async fn a_save_after_the_form_was_read_refuses_an_edit_waiting_to_save() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let (_, keyed) = workshop.add(&ada, workshop.local("keyed", Some(KEY))).await;
    let sealed = workshop.sealed_keys().await;
    let meanwhile =
        "update ai_providers set updated_at = updated_at + interval '1 second' where id = $1";
    let (status, refused) = workshop
        .change_while(&ada, &keyed, workshop.local("keyed", Some(KEY)), meanwhile)
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(refused["code"], "provider_changed");
    assert_eq!(workshop.sealed_keys().await, sealed);
}

#[tokio::test]
async fn an_edit_without_a_revision_is_refused() {
    let db = common::database().await;
    let workshop = Workshop::new(&db.pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let (_, keyed) = workshop.add(&ada, workshop.local("keyed", Some(KEY))).await;
    let path = format!("/{}", keyed["id"].as_str().expect("an id"));
    let form = json!({ "address": keyed["address"], "confirmed_host": keyed["confirmed_host"] });
    let (status, _) = workshop.send(&ada, Method::PUT, &path, Some(form)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
