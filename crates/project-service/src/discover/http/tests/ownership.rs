use tokio::sync::Notify;

use super::*;

#[tokio::test]
async fn settings_keys_and_checks_are_private_to_a_profile() {
    let db = test_support::postgres().await;
    let api = ApiClient::start(&db.pool, Some(fixture_vault())).await;
    assert_eq!(api.save("brave", SEARCH_KEY).await, StatusCode::NO_CONTENT);
    assert_eq!(
        api.edit(json!({
            "action":"add_community","community":{"domain":"Models.Example","name":"Model Club"}
        }))
        .await,
        StatusCode::NO_CONTENT
    );
    let saved = api.settings(PROFILE).await;
    assert_connected(&saved["providers"][1]);
    assert!(
        saved["communities"]
            .as_array()
            .unwrap()
            .contains(&json!({"domain":"models.example","name":"Model Club","custom":true}))
    );
    let other = api.settings(OTHER).await;
    for choice in other["providers"].as_array().unwrap() {
        assert_eq!(choice["has_api_key"], false);
        assert_eq!(choice["connection_revision"], "0");
        assert_unchecked(choice);
    }
    assert!(
        !other["communities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["custom"] == true)
    );
    let foreign = api
        .http
        .post(format!("{}/test", api.url))
        .header("X-Prism3D-Profile", OTHER)
        .json(&json!({"provider":"brave"}))
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), StatusCode::CONFLICT);
    assert_eq!(api.settings(PROFILE).await, saved);
    let bytes: Vec<u8> =
        sqlx::query_scalar("select credential from discover_credentials where provider='brave'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(
        !bytes
            .windows(SEARCH_KEY.len())
            .any(|chunk| chunk == SEARCH_KEY.as_bytes())
    );
}

#[tokio::test]
async fn concurrent_provider_and_community_edits_preserve_each_other() {
    let db = test_support::postgres().await;
    let api = ApiClient::start(&db.pool, Some(fixture_vault())).await;
    let add = |name, domain| {
        api.edit(json!({
            "action":"add_community","community":{"name":name,"domain":domain}
        }))
    };
    let (a, b, brave, tavily) = tokio::join!(
        add("Site A", "models.example"),
        add("Site B", "prints.example"),
        api.save("brave", SEARCH_KEY),
        api.save("tavily", TAVILY_KEY),
    );
    assert_eq!([a, b, brave, tavily], [StatusCode::NO_CONTENT; 4]);
    assert_eq!(
        add("Duplicate", "MODELS.EXAMPLE").await,
        StatusCode::CONFLICT
    );
    let saved = api.settings(PROFILE).await;
    let providers = saved["providers"].as_array().unwrap();
    assert_eq!(
        providers
            .iter()
            .map(|choice| &choice["id"])
            .collect::<Vec<_>>(),
        ["searxng", "brave", "tavily"]
    );
    assert_connected(&providers[1]);
    assert_connected(&providers[2]);
    assert_eq!(saved["communities"].as_array().unwrap().len(), 5);

    let (remove, add) = tokio::join!(
        api.edit(json!({"action":"remove_community","domain":"models.example"})),
        add("Site C", "another.example"),
    );
    assert_eq!([remove, add], [StatusCode::NO_CONTENT; 2]);
    let settings = api.settings(PROFILE).await;
    assert_eq!(settings["providers"], saved["providers"]);
    let communities = settings["communities"].as_array().unwrap();
    assert_eq!(communities.len(), 5);
    assert!(!communities.iter().any(|c| c["domain"] == "models.example"));
    assert!(communities.iter().any(|c| c["domain"] == "another.example"));
}

#[tokio::test]
async fn selected_provider_uses_only_its_own_key_and_community_scope() {
    let db = test_support::postgres().await;
    let api = ApiClient::start(&db.pool, Some(fixture_vault())).await;
    assert_eq!(api.save("brave", SEARCH_KEY).await, StatusCode::NO_CONTENT);
    assert_eq!(api.save("tavily", TAVILY_KEY).await, StatusCode::NO_CONTENT);
    let add =
        json!({"action":"add_community","community":{"name":"Models","domain":"models.example"}});
    assert_eq!(api.edit(add).await, StatusCode::NO_CONTENT);
    let saved = api.settings(PROFILE).await;
    let query =
        json!({"provider":"tavily","query":"clip","domains":["printables.com","models.example"]});
    let response = api.post("search", query.clone()).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["Cache-Control"], "private, no-store");
    let page: Value = response.json().await.unwrap();
    assert_eq!(
        page["results"],
        json!([
            {"title":"Cable clip","url":"https://www.printables.com/model/1",
             "domain":"printables.com","snippet":"A clip","images":[]},
            {"title":"Other clip","url":"https://models.example/items/2",
             "domain":"models.example","snippet":null,"images":[]}
        ])
    );
    assert_eq!(page["partial"], false);
    assert!(page["next_page"].is_null());
    assert_eq!(
        api.remove(&saved["providers"][2]).await,
        StatusCode::NO_CONTENT
    );
    let removed = api.settings(PROFILE).await;
    assert_eq!(removed["communities"], saved["communities"]);
    assert_eq!(removed["providers"][1], saved["providers"][1]);
    assert_eq!(removed["providers"][2]["has_api_key"], false);
    assert_eq!(
        api.post("search", query).await.status(),
        StatusCode::CONFLICT
    );
    assert_eq!(api.test("brave").await, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn stale_removal_does_not_clear_a_same_provider_replacement() {
    let db = test_support::postgres().await;
    let api = ApiClient::start(&db.pool, Some(fixture_vault())).await;
    assert_eq!(api.save("brave", SEARCH_KEY).await, StatusCode::NO_CONTENT);
    let confirmed = api.brave().await;
    assert_eq!(
        api.save("brave", "valid-empty-reply").await,
        StatusCode::NO_CONTENT
    );
    let replacement = api.brave().await;

    assert_eq!(api.remove(&confirmed).await, StatusCode::CONFLICT);
    for invalid in [
        json!({"action":"remove_provider","provider":"brave"}),
        json!({"action":"remove_provider","connection_revision":"0"}),
        json!({"action":"remove_provider","provider":"brave","connection_revision":"not-a-revision"}),
    ] {
        assert_eq!(api.edit(invalid).await, StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert_eq!(api.brave().await, replacement);
    assert_eq!(api.remove(&replacement).await, StatusCode::NO_CONTENT);
    let removed = api.brave().await;
    assert_eq!(removed["has_api_key"], false);
    assert_ne!(
        removed["connection_revision"],
        replacement["connection_revision"]
    );
    assert_eq!(api.remove(&replacement).await, StatusCode::CONFLICT);
}

#[derive(Default)]
struct ProviderGate {
    entered: Notify,
    release: Notify,
}

impl ProviderGate {
    async fn wait_for_request(&self) {
        tokio::time::timeout(std::time::Duration::from_secs(5), self.entered.notified())
            .await
            .expect("provider received the request");
    }
}

async fn slow_reply(
    State(gate): State<Arc<ProviderGate>>,
    Query(query): Query<HashMap<String, String>>,
) -> (StatusCode, Json<Value>) {
    gate.entered.notify_one();
    gate.release.notified().await;
    if query["q"] == "slow (site:printables.com)" {
        return (StatusCode::UNAUTHORIZED, Json(json!({})));
    }
    (StatusCode::OK, Json(json!({"web":{"results":[]}})))
}

// Two service instances share the same database and vault. Only one waits on the provider.
async fn racing_clients(pool: &PgPool) -> (ApiClient, ApiClient, Arc<ProviderGate>) {
    let vault = fixture_vault();
    let gate = Arc::new(ProviderGate::default());
    let routes = Router::new()
        .route("/brave", get(slow_reply))
        .with_state(gate.clone());
    let editor = ApiClient::start(pool, Some(vault.clone())).await;
    let slow = ApiClient::with_providers(pool, Some(vault), routes).await;
    (editor, slow, gate)
}

#[tokio::test]
async fn an_older_search_cannot_replace_a_newer_check_or_connection() {
    let db = test_support::postgres().await;
    let (editor, slow, gate) = racing_clients(&db.pool).await;
    assert_eq!(
        editor.save("brave", SEARCH_KEY).await,
        StatusCode::NO_CONTENT
    );
    for replace in [false, true] {
        let (old, current) = tokio::join!(slow.search("slow"), async {
            gate.wait_for_request().await;
            let result = if replace {
                editor.save("brave", "valid-empty-reply").await
            } else {
                editor.test("brave").await
            };
            assert_eq!(result, StatusCode::NO_CONTENT);
            let current = editor.brave().await;
            assert_connected(&current);
            gate.release.notify_one();
            current
        });
        assert_eq!(old.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(editor.brave().await, current);
    }
}

#[tokio::test]
async fn a_saved_check_cannot_certify_a_replacement_connection() {
    let db = test_support::postgres().await;
    let (editor, slow, gate) = racing_clients(&db.pool).await;
    assert_eq!(
        editor.save("brave", SEARCH_KEY).await,
        StatusCode::NO_CONTENT
    );
    let original = editor.brave().await;
    let (test, replacement) = tokio::join!(slow.test("brave"), async {
        gate.wait_for_request().await;
        // Re-saving even the same key changes the connection being checked.
        assert_eq!(
            editor.save("brave", SEARCH_KEY).await,
            StatusCode::NO_CONTENT
        );
        let current = editor.brave().await;
        gate.release.notify_one();
        current
    });
    assert_eq!(test, StatusCode::CONFLICT);
    assert!(original["connection_revision"].is_string());
    assert!(replacement["connection_revision"].is_string());
    assert_ne!(
        original["connection_revision"],
        replacement["connection_revision"]
    );
    assert_eq!(editor.brave().await, replacement);
    assert_eq!(editor.test("brave").await, StatusCode::NO_CONTENT);
    assert_eq!(
        editor.brave().await["connection_revision"],
        replacement["connection_revision"]
    );
}

#[tokio::test]
async fn a_pending_save_survives_an_edit_to_a_different_provider() {
    let db = test_support::postgres().await;
    let (editor, slow, gate) = racing_clients(&db.pool).await;
    let (save, ()) = tokio::join!(slow.save("brave", SEARCH_KEY), async {
        gate.wait_for_request().await;
        assert_eq!(
            editor.save("tavily", TAVILY_KEY).await,
            StatusCode::NO_CONTENT
        );
        gate.release.notify_one();
    });
    assert_eq!(save, StatusCode::NO_CONTENT);
    let saved = editor.settings(PROFILE).await;
    assert_connected(&saved["providers"][1]);
    assert_connected(&saved["providers"][2]);
}

#[tokio::test]
async fn removing_a_provider_cancels_a_pending_first_save() {
    let db = test_support::postgres().await;
    let (editor, slow, gate) = racing_clients(&db.pool).await;
    let empty = editor.brave().await;
    assert_eq!(empty["has_api_key"], false);
    assert_eq!(empty["connection_revision"], "0");
    let (save, ()) = tokio::join!(slow.save("brave", SEARCH_KEY), async {
        gate.wait_for_request().await;
        assert_eq!(editor.remove(&empty).await, StatusCode::NO_CONTENT);
        gate.release.notify_one();
    });
    assert_eq!(save, StatusCode::CONFLICT);
    let removed = editor.brave().await;
    assert_eq!(removed["has_api_key"], false);
    assert_unchecked(&removed);
    assert_ne!(removed["connection_revision"], empty["connection_revision"]);
    let profile = PROFILE.parse().unwrap();
    assert!(
        store::read_for_check(&db.pool, profile, "brave")
            .await
            .unwrap()
            .is_none()
    );
}
