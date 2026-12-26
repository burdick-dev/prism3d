use prism3d_contracts::storage::objects_v1::bind_owner;

use super::*;

impl ManagedMove {
    async fn totals(&self) -> Value {
        let response = self
            .case
            .api
            .client
            .get(self.case.api.endpoint.replace("/library", "/storage/admin"))
            .header("X-Prism3D-Profile", Uuid::new_v4().to_string())
            .header("X-Prism3D-Role", "admin")
            .send()
            .await
            .unwrap();
        response_json(response, 200).await["project_moves"].clone()
    }

    fn placement(&self) -> String {
        format!("{}/{}/placement", self.case.api.endpoint, self.project())
    }

    async fn status(&self) -> Value {
        let response = self
            .case
            .api
            .client
            .get(self.placement())
            .header("X-Prism3D-Profile", self.case.writer.to_string())
            .send()
            .await
            .unwrap();
        response_json(response, 200).await
    }

    async fn act(&self, body: Value, status: u16) -> Value {
        let response = self
            .case
            .api
            .client
            .post(self.placement())
            .header("X-Prism3D-Profile", self.case.writer.to_string())
            .header("X-Prism3D-Role", "member")
            .json(&body)
            .send()
            .await
            .unwrap();
        if status == 204 {
            assert_eq!(response.status(), 204);
            assert_eq!(response.headers()["cache-control"], "private, no-store");
            return Value::Null;
        }
        response_json(response, status).await
    }

    async fn choice(&self, trigger: TierTrigger) -> Value {
        let version = save_policy(
            &self.registry,
            self.source.into(),
            uuid(&self.case.archive),
            trigger,
        )
        .await;
        json!({
            "policy_id":version.id,"policy_revision":version.revision,
            "location_revision":self.revision(),"previous":null
        })
    }

    async fn review(&self, choice: &Value) -> Value {
        self.act(json!({"action":"preview","choice":choice}), 200)
            .await
    }

    async fn stale(&self, body: Value) {
        assert_eq!(self.act(body, 409).await["code"], "placement_changed");
    }
}

#[tokio::test]
async fn the_member_picker_and_preview_cover_every_retained_version_without_assigning_or_reserving()
{
    let m = ManagedMove::start().await;
    add_pinned_file(&m).await;
    let choice = m.choice(PRESSURE).await;
    let status = m.status().await;
    assert_eq!(status["current"]["id"], m.case.project["location_id"]);
    assert_eq!(
        status["location_revision"],
        m.case.project["location_revision"]
    );
    assert_eq!(status["policies"].as_array().unwrap().len(), 1);
    let rule = &status["policies"][0];
    assert_eq!(rule["id"], choice["policy_id"]);
    assert_eq!(rule["revision"], choice["policy_revision"]);
    assert_eq!(rule["transition"]["trigger"], "available_bytes_at_most");
    assert_eq!(rule["transition"]["value"], "1152921504606846976");
    assert_eq!(rule["transition"]["destination"]["name"], "Archive");
    assert_eq!(rule["transition"]["destination"]["available"], true);
    let preview = m.review(&choice).await;
    assert_eq!(
        preview["impact"],
        json!({"kind":"would_move","versions":6,"charge_bytes":"24576"})
    );
    assert_eq!(preview["latest_save"], "2100-01-01T00:00:00+00:00");
    assert_eq!(&preview["rule"], rule);
    assert_eq!(m.status().await, status);
    assert_eq!(
        m.tiers().assignment(m.case.writer, m.project()).await,
        Ok(None)
    );
    assert_eq!(m.tiers().status(m.case.writer, m.project()).await, Ok(None));
    assert_eq!(
        m.tiers().run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Stay)
    );
    assert_eq!(m.charges().await, (0, 0));
}

#[tokio::test]
async fn an_approved_switch_preserves_active_readers_and_never_reverts_when_the_destination_is_offline()
 {
    let m = ManagedMove::start().await;
    let choice = m.choice(PRESSURE).await;
    let preview = m.review(&choice).await;
    let approval = json!({"action":"approve","choice":choice,"review":preview["review"]});
    m.act(approval.clone(), 204).await;
    m.stale(approval).await;
    let approved = m.status().await;
    assert_eq!(
        m.totals().await,
        json!({"waiting":1,"admitted":0,"blocked":0,"incomplete":0,"switched":0})
    );
    assert_eq!(approved["receipt"]["assignment"], approved["assignment"]);
    assert_eq!(
        approved["assignment"]["policy_revision"],
        choice["policy_revision"]
    );
    assert_eq!(approved["receipt"]["switched"], false);
    assert_eq!(approved["receipt"]["destination"], Value::Null);
    assert_eq!(approved["receipt"]["stale"], false);
    let started = originals::download(&m.case.api, m.case.writer, &m.case.project).await;
    assert_eq!(
        m.tiers().run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Switched)
    );
    assert_eq!(started.bytes().await.unwrap().as_ref(), fixture());
    let moved = m.status().await;
    assert_eq!(
        m.totals().await,
        json!({"waiting":0,"admitted":0,"blocked":0,"incomplete":0,"switched":1})
    );
    assert_eq!(moved["receipt"]["switched"], true);
    assert_eq!(moved["receipt"]["policy_name"], "Archive project");
    assert_eq!(moved["receipt"]["destination"]["id"], m.case.archive);
    assert_eq!(moved["current"]["id"], m.case.archive);
    assert_eq!(moved["policies"], json!([]));
    let offline = m.dest.with_extension("offline");
    tokio::fs::rename(&m.dest, &offline).await.unwrap();
    let outage = m.status().await;
    assert_eq!(outage["current"]["available"], false);
    assert_eq!(outage["current"]["id"], m.case.archive);
    assert_eq!(outage["receipt"]["switched"], true);
    let unavailable = originals::download(&m.case.api, m.case.writer, &m.case.project).await;
    assert_eq!(unavailable.status(), 503);
    tokio::fs::rename(&offline, &m.dest).await.unwrap();
    assert_eq!(m.status().await, moved);
}

#[tokio::test]
async fn only_the_current_project_writer_can_read_review_approve_or_withdraw_even_for_admins() {
    let m = ManagedMove::start().await;
    let choice = m.choice(PRESSURE).await;
    let preview = m.review(&choice).await;
    let approve = json!({"action":"approve","choice":choice,"review":preview["review"]});
    let member = Uuid::new_v4();
    owner_sql!(
        m.case.api.pool(),
        sqlx::query(
            "insert into project_members (project_id,profile_id,access) values ($1,$2,'read')"
        )
        .bind(m.project())
        .bind(member),
        execute
    )
    .unwrap();
    // Even a non-writing membership change invalidates the writer's preview.
    m.stale(approve.clone()).await;
    for admin in [member, Uuid::new_v4()] {
        let client = &m.case.api.client;
        let endpoint = m.placement();
        for request in [
            client.get(&endpoint),
            client
                .post(&endpoint)
                .json(&json!({"action":"preview","choice":choice})),
            client.post(&endpoint).json(&approve),
            client
                .post(&endpoint)
                .json(&json!({"action":"withdraw","operation":Uuid::new_v4()})),
        ] {
            let response = request
                .header("X-Prism3D-Profile", admin.to_string())
                .header("X-Prism3D-Role", "admin")
                .send()
                .await
                .unwrap();
            let denied = response_json(response, 404).await;
            assert_eq!(denied["code"], "project_not_found");
            assert_eq!(denied.as_object().unwrap().len(), 2);
        }
    }
    let malformed = json!({"action":"preview","choice":choice,"destination":m.case.archive});
    assert_eq!(m.act(malformed, 422).await["code"], "invalid_placement");
    assert_eq!(m.status().await["assignment"], Value::Null);
}

#[tokio::test]
async fn a_stay_review_is_bound_to_the_original_policy_revision_and_prior_operation() {
    let m = ManagedMove::start().await;
    let mut choice = m.choice(TierTrigger::Age(Duration::from_hours(24))).await;
    let review = m.review(&choice).await;
    assert_eq!(review["impact"], json!({"kind":"stay"}));
    assert_eq!(review["rule"]["transition"]["value"], "86400000000000");
    assert_eq!(review["rule"]["transition"]["trigger"], "age_ns");
    m.act(
        json!({"action":"approve","choice":choice,"review":review["review"]}),
        204,
    )
    .await;
    let first = m
        .tiers()
        .assignment(m.case.writer, m.project())
        .await
        .unwrap()
        .unwrap();
    choice["previous"] = json!(first.revision);
    let replace = m.review(&choice).await;
    let edit = policy(&m.registry, m.source.into(), None, Some(first.policy)).await;
    let old = json!({"action":"approve","choice":choice,"review":replace["review"]});
    m.stale(old).await;
    assert_eq!(m.status().await["receipt"]["stale"], true);
    choice["policy_revision"] = json!(edit.revision);
    m.stale(json!({"action":"approve","choice":choice,"review":replace["review"]}))
        .await;
    let current = m.review(&choice).await;
    assert_eq!(current["rule"]["transition"], Value::Null);
    m.act(
        json!({"action":"approve","choice":choice,"review":current["review"]}),
        204,
    )
    .await;
    m.stale(json!({"action":"withdraw","operation":first.revision}))
        .await;
    let saved = m.status().await;
    assert_eq!(saved["assignment"]["policy_revision"], json!(edit.revision));
    assert_eq!(saved["receipt"]["stale"], false);
    m.act(
        json!({"action":"withdraw","operation":saved["assignment"]["operation"]}),
        204,
    )
    .await;
    let withdrawn = m.status().await;
    assert_eq!(withdrawn["assignment"], Value::Null);
    assert_eq!(withdrawn["receipt"], Value::Null);
}

#[tokio::test]
async fn a_blocked_whole_project_preview_cannot_be_used_to_approve() {
    let m = ManagedMove::with_archive_quota(Some(4096)).await;
    let choice = m.choice(PRESSURE).await;
    let review = m.review(&choice).await;
    assert_eq!(
        review["impact"],
        json!({"kind":"blocked","location_id":m.case.archive,"reason":"capacity"})
    );
    assert_eq!(review["review"], Value::Null);
    m.stale(json!({"action":"approve","choice":choice,"review":""}))
        .await;
    assert_eq!(m.status().await["assignment"], Value::Null);
    assert_eq!(m.charges().await, (0, 0));
}

#[tokio::test]
async fn an_unreachable_archive_blocks_even_a_future_transition_and_recovers_in_place() {
    let m = ManagedMove::start().await;
    let choice = m.choice(TierTrigger::Age(Duration::from_hours(24))).await;
    let review = m.review(&choice).await;
    let offline = m.dest.with_extension("offline");
    tokio::fs::rename(&m.dest, &offline).await.unwrap();
    let blocked = m.review(&choice).await;
    assert_eq!(
        blocked["impact"],
        json!({"kind":"blocked","location_id":m.case.archive,"reason":"unavailable"})
    );
    assert_eq!(
        blocked["rule"]["transition"]["destination"]["available"],
        false
    );
    m.stale(json!({"action":"approve","choice":choice,"review":review["review"]}))
        .await;
    tokio::fs::rename(&offline, &m.dest).await.unwrap();
    assert_eq!(m.review(&choice).await, review);
}

#[tokio::test]
async fn a_missing_storage_object_blocks_the_source_not_the_writers_access() {
    let m = ManagedMove::start().await;
    let choice = m.choice(PRESSURE).await;
    owner_sql!(
        m.case.api.pool(),
        sqlx::query(
            "update project_managed_objects set object_id=$1
            where digest=(select digest from project_managed_objects order by digest limit 1)"
        )
        .bind(Uuid::new_v4()),
        execute
    )
    .unwrap();
    let blocked = m.review(&choice).await;
    assert_eq!(
        blocked["impact"],
        json!({
            "kind":"blocked", "reason":"unavailable", "location_id":Uuid::from(m.source)
        })
    );
    assert_eq!(blocked["review"], Value::Null);
    assert_eq!(m.status().await["current"]["available"], true);
}

#[tokio::test]
async fn changed_pins_block_the_receipt_even_before_the_next_worker_pass() {
    let m = ManagedMove::start().await;
    let approved = m.approve(PRESSURE).await;
    owner_sql!(
        m.case.api.pool(),
        sqlx::query("update project_file_revisions set pinned=true"),
        execute
    )
    .unwrap();
    let status = m.status().await;
    assert_eq!(status["receipt"]["stale"], true);
    assert_eq!(status["receipt"]["blocked_step"], Value::Null);
    assert_eq!(status["assignment"]["operation"], json!(approved.revision));
    assert_eq!(m.charges().await, (0, 0));
    assert!(matches!(
        m.tiers().run_once(m.project(), UNIX_EPOCH).await,
        Ok(Outcome::Blocked { .. })
    ));
    assert_eq!(m.totals().await["blocked"], 1);
}

#[tokio::test]
async fn interrupted_withdrawal_can_only_finish_the_exact_unswitched_operation() {
    let m = recovery::interrupted().await;
    assert_eq!(m.totals().await["incomplete"], 1);
    let status = m.status().await;
    let receipt = &status["receipt"];
    assert_eq!(receipt["switched"], false);
    assert_eq!(receipt["blocked_step"], "switch");
    assert_eq!(receipt["destination"]["id"], m.case.archive);
    assert_eq!(receipt["stale"], false);
    let approved = m
        .tiers()
        .assignment(m.case.writer, m.project())
        .await
        .unwrap()
        .unwrap();
    let (grant, access) = bind_owner(project_service::PROJECTS_OWNER.into());
    m.registry
        .objects(access)
        .unassign_policy(&grant, approved)
        .await
        .unwrap();
    let interrupted = m.status().await;
    assert_eq!(interrupted["assignment"], Value::Null);
    assert_eq!(&interrupted["receipt"], receipt);
    m.stale(json!({"action":"withdraw","operation":Uuid::new_v4()}))
        .await;
    m.act(
        json!({"action":"withdraw","operation":approved.revision}),
        204,
    )
    .await;
    assert_eq!(m.status().await["receipt"], Value::Null);
    assert_eq!(
        m.case.detail(m.case.writer).await["location_id"],
        m.case.project["location_id"]
    );
}

#[tokio::test]
async fn storage_alone_never_confirms_an_approval_and_recovery_does_not_require_approving_again() {
    let m = ManagedMove::start().await;
    let approved = m.approve(PRESSURE).await;
    owner_sql!(
        m.case.api.pool(),
        sqlx::query("delete from project_tier_moves"),
        execute
    )
    .unwrap();
    let status = m.status().await;
    assert_eq!(status["assignment"]["operation"], json!(approved.revision));
    assert_eq!(status["receipt"], Value::Null);
    m.act(
        json!({"action":"withdraw","operation":approved.revision}),
        204,
    )
    .await;
    assert_eq!(m.status().await["assignment"], Value::Null);
    owner_sql!(
        m.case.api.pool(),
        sqlx::query("alter table project_tier_moves rename to interrupted"),
        execute
    )
    .unwrap();
    let response = m
        .case
        .api
        .get(&format!("/{}/placement", m.project()), Some(m.case.writer))
        .await;
    assert_eq!(
        response_json(response, 503).await["code"],
        "placement_unavailable"
    );
}
