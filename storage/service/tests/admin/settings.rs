use std::sync::Arc;

use prism3d_storage::registry::settings::{Error, Update, apply, read};
use prism3d_storage::registry::{LocalRegistry, Locations};
use serde_json::{Value, json};

use super::*;

struct Session {
    locations: Locations,
    host: Host,
    caller: Caller,
    initial: Uuid,
}

impl Session {
    async fn open(registry: LocalRegistry) -> Self {
        let registry = Arc::new(registry);
        let id = registry.installation().await.unwrap().initial;
        registry
            .initialize_fresh_local(id, ROOT, "Local")
            .await
            .unwrap();
        let (issuer, host) = bind_host();
        Self {
            locations: registry.locations(),
            caller: host.sign_in(&issuer),
            host,
            initial: id.into(),
        }
    }

    async fn overview(&self) -> Value {
        let report = read(&self.locations, &self.host, &self.caller)
            .await
            .unwrap();
        serde_json::to_value(report).unwrap()
    }

    async fn save(&self, value: Value) -> Result<(), Error> {
        let update = serde_json::from_value(value).unwrap();
        apply(&self.locations, &self.host, &self.caller, update).await
    }

    async fn archive(&self) -> Value {
        self.save(json!({"action":"add_filesystem","root":OTHER,"name":"Archive"}))
            .await
            .unwrap();
        self.overview().await["locations"][0].clone()
    }
}

#[tokio::test]
async fn catalog_filters_paths_and_reports_an_offline_mount_without_redirecting() {
    on_both_engines(async |fixture| {
        let mut roots = fixture.roots.clone();
        roots.insert("/private/path".into(), fixture.path(OTHER).into());
        let s = Session::open(fixture.connect_with(roots).await).await;
        let report = s.overview().await;
        assert_eq!(report["roots"], json!([OTHER]));
        assert_eq!(report["can_add_s3"], false);
        let local = &report["locations"][0];
        assert_eq!(local["kind"], "local");
        assert_eq!(local["removable"], false);
        assert_eq!(local["capacity"]["warning"], json!({"kind":"off"}));
        assert_eq!(
            s.save(json!({"action":"add_filesystem","root":"/private/path","name":"Folder"}))
                .await,
            Err(Error::Invalid)
        );
        let archive = s.archive().await;
        assert_eq!(archive["kind"], "mount");
        assert_eq!(archive["removable"], true);
        let path = fixture.path(OTHER);
        assert!(
            !s.overview()
                .await
                .to_string()
                .contains(path.to_str().unwrap())
        );
        let offline = path.with_extension("offline");
        fs::rename(path, &offline).await.unwrap();
        let report = s.overview().await;
        assert_eq!(report["locations"][0]["health"], "unavailable");
        assert_eq!(report["locations"][0]["capacity"], Value::Null);
        assert_eq!(report["locations"][1]["health"], "available");
        fs::create_dir(path).await.unwrap();
        assert_eq!(s.overview().await["locations"][0]["health"], "wrong_root");
        fs::remove_dir(path).await.unwrap();
        fs::rename(offline, path).await.unwrap();
        assert_eq!(s.overview().await["locations"][0]["health"], "available");
    })
    .await;
}

#[tokio::test]
async fn the_suggestion_survives_restart_and_cannot_select_a_missing_mount_or_be_removed() {
    on_both_engines(async |fixture| {
        let s = Session::open(fixture.connect().await).await;
        let archive = s.archive().await;
        let initial = &s.overview().await["suggestion"];
        assert_eq!(initial["id"], json!(s.initial));
        let change = json!({"action":"suggest","id":archive["id"],"revision":initial["revision"]});
        let mount = fixture.path(OTHER);
        let offline = mount.with_extension("offline");
        fs::rename(mount, &offline).await.unwrap();
        assert_eq!(s.save(change.clone()).await, Err(Error::Unavailable));
        fs::rename(offline, mount).await.unwrap();
        s.save(change.clone()).await.unwrap();
        let restarted = Session::open(fixture.connect().await).await;
        let report = restarted.overview().await;
        let saved = &report["suggestion"];
        assert_eq!(saved["id"], archive["id"]);
        assert_eq!(report["locations"][0]["removable"], false);
        let remove = json!({"action":"remove","id":archive["id"],"revision":archive["revision"]});
        assert_eq!(restarted.save(remove.clone()).await, Err(Error::Conflict));
        restarted
            .save(json!({"action":"suggest","id":s.initial,"revision":saved["revision"]}))
            .await
            .unwrap();
        assert_eq!(restarted.save(change).await, Err(Error::Conflict));
        restarted.save(remove).await.unwrap();
    })
    .await;
}

#[tokio::test]
async fn capacity_edits_preserve_exact_counts_units_and_revision_guards() {
    on_both_engines(async |fixture| {
        let s = Session::open(fixture.connect().await).await;
        let archive = s.archive().await;
        let id = &archive["id"];
        let quota = json!({"action":"quota","id":id,"revision":archive["revision"],"bytes":"9007199254740993"});
        s.save(quota.clone()).await.unwrap();
        assert_eq!(s.save(quota).await, Err(Error::Conflict));
        for warning in [
            json!({"kind":"percent","value":20}),
            json!({"kind":"bytes","value":"9007199254740992"}),
            json!({"kind":"off"}),
        ] {
            let revision = &s.overview().await["locations"][0]["revision"];
            s.save(json!({"action":"warning","id":id,"revision":revision,"warning":warning})).await.unwrap();
            let capacity = &s.overview().await["locations"][0]["capacity"];
            assert_eq!(capacity["warning"], warning);
            assert_eq!(capacity["admin_quota_bytes"], "9007199254740993");
            assert_eq!(capacity["quota_bytes"], "9007199254740993");
            assert_eq!(capacity["charged_bytes"], "0");
            assert_eq!(capacity["pending_bytes"], "0");
        }
        let revision = &s.overview().await["locations"][0]["revision"];
        for bytes in ["", "-1", "2.5", "9223372036854775808", "0"] {
            let edit = json!({"action":"quota","id":id,"revision":revision,"bytes":bytes});
            assert_eq!(s.save(edit).await, Err(Error::Invalid));
        }
        let remove = json!({"action":"remove","id":id,"revision":revision});
        s.save(json!({"action":"rename","id":id,"revision":revision,"name":"Archive two"})).await.unwrap();
        assert_eq!(s.save(remove).await, Err(Error::Conflict));
        let renamed = &s.overview().await["locations"][0];
        assert_eq!(renamed["name"], "Archive two");
        s.save(json!({"action":"remove","id":id,"revision":renamed["revision"]})).await.unwrap();
        assert_eq!(s.overview().await["locations"].as_array().unwrap().len(), 1);
    }).await;
}

#[tokio::test]
async fn policy_versions_round_trip_without_assigning_or_exposing_any_subject() {
    on_both_engines(async |fixture| {
        let s = Session::open(fixture.connect().await).await;
        let archive = s.archive().await;
        let mut edit = json!({"action":"save_policy","id":null,"revision":null,
            "name":"Local first","initial_id":s.initial,"transition":null});
        s.save(edit.clone()).await.unwrap();
        let mut policy = s.overview().await["policies"][0].clone();
        edit["id"] = policy["id"].clone();
        assert_eq!(s.save(edit.clone()).await, Err(Error::Invalid));
        for (trigger, value) in [
            ("age_seconds", "604800"),
            ("age_seconds", "0.000000001"),
            ("available_bytes", "9223372036854775807"),
        ] {
            edit["revision"] = policy["revision"].clone();
            edit["transition"] =
                json!({"destination_id":archive["id"],"trigger":trigger,"value":value});
            s.save(edit.clone()).await.unwrap();
            assert_eq!(s.save(edit.clone()).await, Err(Error::Conflict));
            let updated = s.overview().await;
            assert_eq!(updated["locations"][0]["removable"], false);
            policy = updated["policies"][0].clone();
            assert_eq!(policy["transition"], edit["transition"]);
            assert_eq!(policy["initial_id"], json!(s.initial));
            assert_ne!(policy["revision"], edit["revision"]);
        }
        edit["revision"] = policy["revision"].clone();
        for value in ["1.0000000001", "2.", ".5", "1e3", "9223372037", "1.3e2"] {
            edit["transition"] =
                json!({"destination_id":archive["id"],"trigger":"age_seconds","value":value});
            assert_eq!(s.save(edit.clone()).await, Err(Error::Invalid));
        }
        s.save(json!({"action":"remove_policy","id":policy["id"],"revision":policy["revision"]}))
            .await
            .unwrap();
        let updated = s.overview().await;
        assert_eq!(updated["policies"], json!([]));
        assert_eq!(updated["locations"][0]["removable"], true);
    })
    .await;
}

#[tokio::test]
async fn the_catalog_and_edits_recheck_admin_before_looking_at_request_data() {
    on_both_engines(async |fixture| {
        let s = Session::open(fixture.connect().await).await;
        let body = json!({"action":"rotate","id":s.initial,"revision":Uuid::nil(),
            "access_key_id":"invalid key","secret_access_key":"never-echo"});
        assert_eq!(s.save(body.clone()).await, Err(Error::Invalid));
        s.host.generation.fetch_add(1, Ordering::Relaxed);
        assert_eq!(s.save(body).await, Err(Error::Forbidden));
        assert_eq!(
            read(&s.locations, &s.host, &s.caller).await.err(),
            Some(Error::Forbidden)
        );
        s.host.available.store(false, Ordering::Relaxed);
        assert_eq!(
            read(&s.locations, &s.host, &s.caller).await.err(),
            Some(Error::Unavailable)
        );
    })
    .await;
}

#[test]
fn missing_edit_preconditions_and_unknown_fields_are_not_clear_commands() {
    for (status, code, error) in [
        (403, "forbidden", Error::Forbidden),
        (409, "storage_conflict", Error::Conflict),
        (422, "invalid_storage_settings", Error::Invalid),
        (503, "storage_unavailable", Error::Unavailable),
    ] {
        assert_eq!((error.status(), error.code()), (status, code));
    }
    for invalid in [
        json!({"action":"quota","id":Uuid::nil(),"revision":Uuid::nil()}),
        json!({"action":"save_policy","name":"Example","initial_id":Uuid::nil(),"transition":null}),
        json!({"action":"add_filesystem","root":OTHER,"name":"Folder","path":"/other"}),
        json!({"action":"warning","id":Uuid::nil(),"revision":Uuid::nil(),"warning":{"kind":"off","value":1}}),
    ] {
        assert!(serde_json::from_value::<Update>(invalid).is_err());
    }
}
