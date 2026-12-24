use super::revisions::uuid;
use super::*;
use reqwest::{Method, RequestBuilder};

const SCOPE: &str = "X-Prism3D-Design-Scope";

impl Api {
    pub(super) fn designs(&self, profile: Uuid, method: Method) -> RequestBuilder {
        let base = self.endpoint.strip_suffix("/library").unwrap();
        self.client
            .request(method, format!("{base}/designs"))
            .header("X-Prism3D-Profile", profile.to_string())
    }

    pub(super) async fn queue(&self, profile: Uuid) -> Value {
        let reply = self.designs(profile, Method::GET).send().await.unwrap();
        response_json(reply, 200).await
    }

    pub(super) async fn create_design(&self, profile: Uuid, body: &Value, status: u16) -> Value {
        let reply = self
            .designs(profile, Method::POST)
            .json(body)
            .send()
            .await
            .unwrap();
        response_json(reply, status).await
    }

    pub(super) async fn change_design(&self, profile: Uuid, change: Value, status: u16) -> Value {
        let revision = &self.queue(profile).await["revision"];
        let body = json!({"revision":revision, "change":change});
        let reply = self
            .designs(profile, Method::PUT)
            .json(&body)
            .send()
            .await
            .unwrap();
        response_json(reply, status).await
    }
}

fn idea(title: &str) -> Value {
    json!({"request_id":Uuid::new_v4(), "details":{"title":title}})
}

async fn assert_scope_rejected(request: RequestBuilder) {
    let error = response_json(request.send().await.unwrap(), 412).await;
    assert_eq!(error, json!({"error":"Refresh My Designs and try again."}));
}

fn ids(queue: &Value) -> Vec<Uuid> {
    queue["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| uuid(&item["id"]))
        .collect()
}

#[tokio::test]
async fn a_personal_list_needs_no_storage_or_workshop_and_survives_a_restart() {
    let api = Api::start(Config::default()).await;
    let owner = Uuid::new_v4();
    assert_eq!(api.queue(owner).await["items"], json!([]));
    let first = api.create_design(owner, &idea("  Hinge  "), 201).await;
    let details = json!({
        "title":"Try PETG", "notes":"First line\nSecond line", "stage":"testing",
        "priority":"high", "printer_type":"CoreXY", "material":"PETG",
        "source_url":"https://models.invalid/hinge?variant=1#files"
    });
    let request = json!({"request_id":Uuid::new_v4(),"details":details});
    let second = api.create_design(owner, &request, 201).await;
    let db = api.database.clone();
    drop(api);
    let api = Api::start_on(db, Config::default()).await;
    let list = api.queue(owner).await;
    assert_eq!(
        list["items"],
        json!([
            {"id":first["id"],"status":"active","target":null,"details":{
                "title":"Hinge","notes":null,"source_url":null,"stage":"idea",
                "priority":"normal","printer_type":null,"material":null
            }},
            {"id":second["id"],"status":"active","target":null,"details":details}
        ])
    );
    assert_eq!(api.queue(Uuid::new_v4()).await["items"], json!([]));
}

#[tokio::test]
async fn a_source_link_is_saved_as_text_not_fetched_by_the_service() {
    let api = Api::start(Config::default()).await;
    let owner = Uuid::new_v4();
    let site = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/model", site.local_addr().unwrap());
    let mut request = idea("Possible hinge");
    request["details"]["source_url"] = json!(url);
    let save_and_read = async {
        api.create_design(owner, &request, 201).await;
        api.queue(owner).await
    };
    tokio::select! {
        biased;
        _ = site.accept() => panic!("saving a link contacted the site"),
        list = save_and_read => assert_eq!(list["items"][0]["details"]["source_url"], url),
    }
}

#[tokio::test]
async fn a_retry_cannot_duplicate_overwrite_or_resurrect_an_experiment() {
    let api = Api::start(Config::default()).await;
    let owner = Uuid::new_v4();
    let request = idea("Hinge");
    let send = || api.designs(owner, Method::POST).json(&request).send();
    let (a, b) = tokio::join!(send(), send());
    let (a, b) = (a.unwrap(), b.unwrap());
    let (created, replay) = if a.status() == 201 { (a, b) } else { (b, a) };
    let receipt = response_json(created, 201).await;
    assert_eq!(response_json(replay, 200).await, receipt);
    let id = uuid(&receipt["id"]);
    let mut changed = request.clone();
    changed["details"]["title"] = json!("Other");
    api.create_design(owner, &changed, 409).await;
    let edit = json!({"action":"edit","id":id,"details":{"title":"New hinge","priority":"low"}});
    api.change_design(owner, edit, 200).await;
    let edited = api.queue(owner).await;
    assert_eq!(api.create_design(owner, &request, 200).await, receipt);
    assert_eq!(api.queue(owner).await, edited);
    assert_eq!(edited["items"][0]["details"]["title"], "New hinge");
    api.change_design(owner, json!({"action":"remove","id":id}), 200)
        .await;
    api.create_design(owner, &request, 409).await;
    assert_eq!(api.queue(owner).await["items"], json!([]));
    let fresh = api.create_design(owner, &idea("Hinge"), 201).await;
    assert_ne!(fresh, receipt);
}

#[tokio::test]
async fn a_draft_cannot_follow_a_session_switch_even_when_both_lists_are_empty() {
    let api = Api::start(Config::default()).await;
    let (original, current) = (Uuid::new_v4(), Uuid::new_v4());
    let draft = idea("Private hinge");
    let save = |profile| {
        api.designs(profile, Method::POST)
            .header(SCOPE, original.to_string())
            .json(&draft)
    };
    assert_scope_rejected(save(current)).await;
    for profile in [original, current] {
        assert_eq!(
            api.queue(profile).await,
            json!({"scope":profile,"revision":Uuid::nil(),"items":[]})
        );
    }
    let receipt = response_json(save(original).send().await.unwrap(), 201).await;
    let saved = api.queue(original).await;
    assert_eq!(saved["scope"], json!(original));
    assert_eq!(ids(&saved), [uuid(&receipt["id"])]);
}

#[tokio::test]
async fn a_stale_scope_blocks_reads_and_edits_even_with_a_current_revision() {
    let api = Api::start(Config::default()).await;
    let (original, current) = (Uuid::new_v4(), Uuid::new_v4());
    let previous = api.queue(original).await;
    let added = api.create_design(current, &idea("Private"), 201).await;
    let before = api.queue(current).await;
    let update = json!({
        "revision":before["revision"],
        "change":{"action":"complete","id":added["id"]}
    });
    let stale = previous["scope"].as_str().unwrap();
    assert_scope_rejected(api.designs(current, Method::GET).header(SCOPE, stale)).await;
    let edit = |scope: &str| {
        api.designs(current, Method::PUT)
            .header(SCOPE, scope)
            .json(&update)
    };
    assert_scope_rejected(edit(stale)).await;
    assert_eq!(api.queue(current).await, before);
    assert_eq!(api.queue(original).await, previous);
    let matching = edit(before["scope"].as_str().unwrap());
    response_json(matching.send().await.unwrap(), 200).await;
    assert_eq!(api.queue(current).await["items"][0]["status"], "completed");
}

#[tokio::test]
async fn malformed_or_duplicate_scopes_are_not_treated_as_absent() {
    let api = Api::start(Config::default()).await;
    let owner = Uuid::new_v4();
    let scope = owner.to_string();
    for method in [Method::GET, Method::POST, Method::PUT] {
        let request = || api.designs(owner, method.clone());
        assert_scope_rejected(request().header(SCOPE, "")).await;
        assert_scope_rejected(request().header(SCOPE, "not-a-uuid")).await;
        assert_scope_rejected(request().header(SCOPE, &scope).header(SCOPE, &scope)).await;
    }
}

#[tokio::test]
async fn a_profile_cannot_read_reorder_or_mutate_another_persons_ideas() {
    let api = Api::start(Config::default()).await;
    let (owner, other) = (Uuid::new_v4(), Uuid::new_v4());
    let request = idea("Private");
    let mine = api.create_design(owner, &request, 201).await;
    let theirs = api.create_design(other, &request, 201).await;
    let id = uuid(&mine["id"]);
    let before = api.queue(owner).await;
    let separate = api.queue(other).await;
    assert_ne!(mine, theirs);
    assert_eq!(ids(&separate), [uuid(&theirs["id"])]);
    for action in ["remove", "set_aside", "complete", "resume", "reopen"] {
        api.change_design(other, json!({"action":action,"id":id}), 404)
            .await;
    }
    api.change_design(
        other,
        json!({"action":"edit","id":id,"details":{"title":"Changed"}}),
        404,
    )
    .await;
    for (source, before) in [(mine.clone(), theirs.clone()), (theirs, mine)] {
        let change = json!({"action":"move","id":source["id"],"before":before["id"]});
        api.change_design(other, change, 404).await;
    }
    assert_eq!(api.queue(owner).await, before);
    assert_eq!(api.queue(other).await, separate);
}

#[tokio::test]
async fn manual_order_is_independent_of_priority_stage_and_lifecycle() {
    let api = Api::start(Config::default()).await;
    let owner = Uuid::new_v4();
    for name in ["One", "Two", "Three"] {
        api.create_design(owner, &idea(name), 201).await;
    }
    let original = api.queue(owner).await;
    let [a, b, c]: [Uuid; 3] = ids(&original).try_into().unwrap();
    let edit = |stage: &str| json!({"action":"edit","id":c,"details":{"title":"Three","stage":stage,"priority":"high"}});
    api.change_design(owner, edit("ready"), 200).await;
    let ready = api.queue(owner).await;
    assert_eq!(ids(&ready), [a, b, c]);
    assert_eq!(ready["items"][2]["status"], "active");
    assert_eq!(ready["items"][2]["details"]["stage"], "ready");
    api.change_design(owner, edit("design"), 200).await;
    let step = |action: &str| json!({"action":action,"id":b});
    api.change_design(owner, step("set_aside"), 200).await;
    let aside = api.queue(owner).await;
    assert_eq!(aside["items"][1]["status"], "set_aside");
    api.change_design(owner, step("reopen"), 409).await;
    for (id, before) in [(a, b), (b, c)] {
        let change = json!({"action":"move","id":id,"before":before});
        api.change_design(owner, change, 404).await;
    }
    api.change_design(owner, json!({"action":"move","id":a}), 422)
        .await;
    api.change_design(owner, json!({"action":"move","id":a,"before":a}), 422)
        .await;
    assert_eq!(api.queue(owner).await, aside);
    api.change_design(owner, json!({"action":"move","id":c,"before":a}), 200)
        .await;
    api.change_design(owner, step("resume"), 200).await;
    let resumed = api.queue(owner).await;
    assert_eq!(ids(&resumed), [c, b, a]);
    assert_eq!(resumed["items"][0]["details"]["priority"], "high");
    assert_eq!(resumed["items"][0]["details"]["stage"], "design");
    assert_eq!(resumed["items"][1]["status"], "active");
    api.change_design(owner, step("complete"), 200).await;
    assert_eq!(api.queue(owner).await["items"][1]["status"], "completed");
    api.change_design(owner, step("resume"), 409).await;
    api.change_design(owner, step("reopen"), 200).await;
    assert_eq!(api.queue(owner).await["items"], resumed["items"]);
    api.change_design(owner, json!({"action":"move","id":c,"before":null}), 200)
        .await;
    assert_eq!(ids(&api.queue(owner).await), [b, a, c]);
}

#[tokio::test]
async fn two_tabs_cannot_silently_overwrite_the_same_list_revision() {
    let api = Api::start(Config::default()).await;
    let owner = Uuid::new_v4();
    let receipt = api.create_design(owner, &idea("Original"), 201).await;
    let before = api.queue(owner).await;
    let send = |title: &str| {
        let change = json!({"action":"edit","id":receipt["id"],"details":{"title":title}});
        let body = json!({"revision":before["revision"],"change":change});
        api.designs(owner, Method::PUT).json(&body).send()
    };
    let (a, b) = tokio::join!(send("First"), send("Second"));
    let (a, b) = (a.unwrap(), b.unwrap());
    let (winner, loser, title) = if a.status() == 200 {
        (a, b, "First")
    } else {
        (b, a, "Second")
    };
    let revision = response_json(winner, 200).await;
    response_json(loser, 409).await;
    let after = api.queue(owner).await;
    assert_eq!(after["revision"], revision["revision"]);
    assert_ne!(after["revision"], before["revision"]);
    assert_eq!(after["items"][0]["details"]["title"], title);
}

#[tokio::test]
async fn only_a_trusted_profile_and_well_formed_bounded_requests_are_accepted() {
    let api = Api::start(Config::default()).await;
    let owner = Uuid::new_v4();
    let url = api
        .designs(owner, Method::GET)
        .build()
        .unwrap()
        .url()
        .clone();
    for method in [Method::GET, Method::POST, Method::PUT] {
        let request = api
            .client
            .request(method.clone(), url.clone())
            .json(&idea("No owner"));
        response_json(request.send().await.unwrap(), 401).await;
        let scoped = || {
            api.client
                .request(method.clone(), url.clone())
                .header(SCOPE, owner.to_string())
        };
        response_json(scoped().send().await.unwrap(), 401).await;
        let invalid = scoped().header("X-Prism3D-Profile", "invalid");
        response_json(invalid.send().await.unwrap(), 401).await;
        let ambiguous = api
            .designs(owner, method)
            .header("X-Prism3D-Profile", Uuid::new_v4().to_string());
        response_json(ambiguous.send().await.unwrap(), 401).await;
    }
    for (field, value) in [
        ("title", json!("  ")),
        ("title", json!("x".repeat(201))),
        ("title", json!("A\nB")),
        ("notes", json!("x".repeat(4001))),
        ("notes", json!("a\0b")),
        ("priority", json!("urgent")),
        ("stage", json!("completed")),
        ("printer_type", json!("x".repeat(121))),
        ("material", json!("bad\tname")),
        ("source_url", json!("file:///design")),
        ("source_url", json!("https://user@example.com/")),
        ("source_url", json!("https://example.com/a b")),
        ("profile_id", json!(owner)),
    ] {
        let mut body = idea("Idea");
        body["details"][field] = value;
        api.create_design(owner, &body, 422).await;
    }
    let mut body = idea("Test");
    body["owner"] = json!(owner);
    api.create_design(owner, &body, 422).await;
    api.create_design(owner, &idea(&"x".repeat(40000)), 413)
        .await;
    api.change_design(owner, json!({"action":"unknown"}), 422)
        .await;
    assert_eq!(api.queue(owner).await["items"], json!([]));
}

#[tokio::test]
async fn priority_edits_preserve_notes_and_preferences_until_explicitly_cleared() {
    let api = Api::start(Config::default()).await;
    let owner = Uuid::new_v4();
    let mut request = idea("Hinge");
    request["details"]["notes"] = json!("Try 3 mm");
    request["details"]["stage"] = json!("testing");
    request["details"]["material"] = json!("PETG");
    let created = api.create_design(owner, &request, 201).await;
    let edit = |details: Value| json!({"action":"edit","id":created["id"],"details":details});
    api.change_design(owner, edit(json!({"title":"Hinge","priority":"high"})), 200)
        .await;
    let after = api.queue(owner).await;
    let details = &after["items"][0]["details"];
    assert_eq!(details["stage"], "testing");
    assert_eq!(details["material"], "PETG");
    assert_eq!(details["notes"], "Try 3 mm");
    assert_eq!(details["priority"], "high");
    for invalid in [
        json!({"notes":42}),
        json!({"title":""}),
        json!({"owner":owner}),
    ] {
        api.change_design(owner, edit(invalid), 422).await;
    }
    assert_eq!(api.queue(owner).await, after);
    api.change_design(owner, edit(json!({"notes":null,"stage":"preparing"})), 200)
        .await;
    let cleared = api.queue(owner).await;
    assert_eq!(cleared["items"][0]["details"]["notes"], Value::Null);
    assert_eq!(cleared["items"][0]["details"]["stage"], "preparing");
    assert_eq!(cleared["items"][0]["details"]["material"], "PETG");
}

#[tokio::test]
async fn a_page_cursor_cannot_mix_profiles_or_list_versions() {
    let api = Api::start(Config::default()).await;
    let owner = Uuid::new_v4();
    let mut expected = Vec::new();
    for n in 0..101 {
        let saved = api
            .create_design(owner, &idea(&format!("Experiment {n}")), 201)
            .await;
        expected.push(uuid(&saved["id"]));
    }
    let first = api.queue(owner).await;
    assert_eq!(first["scope"], json!(owner));
    assert_eq!(ids(&first), expected[..100]);
    assert_eq!(uuid(&first["next"]), expected[99]);
    let page = |profile| {
        api.designs(profile, Method::GET).query(&[
            ("after", uuid(&first["next"])),
            ("revision", uuid(&first["revision"])),
        ])
    };
    let scoped = |profile| page(profile).header(SCOPE, first["scope"].as_str().unwrap());
    let last = response_json(scoped(owner).send().await.unwrap(), 200).await;
    assert_eq!(ids(&last), expected[100..]);
    assert_eq!(last["scope"], first["scope"]);
    assert_eq!(last["revision"], first["revision"]);
    assert!(last.get("next").is_none());
    let malformed = api
        .designs(owner, Method::GET)
        .query(&[("after", "invalid")]);
    response_json(malformed.send().await.unwrap(), 422).await;
    let other = Uuid::new_v4();
    assert_scope_rejected(scoped(other)).await;
    response_json(page(other).send().await.unwrap(), 409).await;
    api.change_design(
        owner,
        json!({"action":"move","id":expected[100],"before":expected[0]}),
        200,
    )
    .await;
    response_json(scoped(owner).send().await.unwrap(), 409).await;
    assert_eq!(ids(&api.queue(owner).await)[0], expected[100]);
}

#[tokio::test]
async fn database_failure_does_not_claim_the_list_is_empty_or_expose_sql() {
    let api = Api::start(Config::default()).await;
    let owner = Uuid::new_v4();
    api.create_design(owner, &idea("Private design"), 201).await;
    owner_sql!(
        api.pool(),
        sqlx::query("drop view project_design_list"),
        execute
    )
    .unwrap();
    let response = api.designs(owner, Method::GET).send().await.unwrap();
    let error = response_json(response, 500).await.to_string();
    assert!(!error.contains("project_design_list")); // allow-text-assert: database details are private
    assert!(!error.contains("Private design")); // allow-text-assert: another failure must not expose the design
}
