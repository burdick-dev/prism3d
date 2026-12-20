//! Each person's preferred and backup invoice models (ADR 0027): their own, picked from a
//! connected provider, and removed with that connection or when it moves to another address.

use reqwest::StatusCode;
use serde_json::Value;
use serde_json::json;

use crate::KEY;
use crate::Workshop;
use crate::anthropic;
use crate::common;
use crate::settings_key;

fn pick(provider: &Value, model: &str) -> Value {
    json!({ "provider": provider["id"], "model": model })
}

fn shown(provider: &Value, model: &str) -> Value {
    json!({
        "kind": provider["kind"],
        "address": provider["address"],
        "shared": provider["shared"],
        "model": model,
        "provider": provider["id"],
    })
}

/// A workshop with Anthropic and a local server connected, and Ada and Grace signed in.
async fn connected(pool: &sqlx::PgPool) -> (Workshop, String, String, Value, Value) {
    let workshop = Workshop::new(pool, settings_key()).await;
    let ada = workshop.person("Ada").await;
    let grace = workshop.person("Grace").await;
    let (_, claude) = workshop.add(&ada, anthropic(Some(KEY))).await;
    let (_, local) = workshop.add(&ada, workshop.local("v1", None)).await;
    (workshop, ada, grace, claude, local)
}

#[tokio::test]
async fn each_person_chooses_their_own_preferred_and_backup_model() {
    let db = common::database().await;
    let (workshop, ada, grace, claude, local) = connected(&db.pool).await;
    let none = json!({ "preferred": null, "backup": null });
    assert_eq!(
        workshop.invoice_models(&ada, None).await,
        (StatusCode::OK, none.clone())
    );
    let picks = json!({
        "preferred": pick(&claude, " claude-sonnet-5-5 "),
        "backup": pick(&local, "qwen3-vl"),
    });
    let (status, chosen) = workshop.invoice_models(&ada, Some(picks)).await;
    assert_eq!(status, StatusCode::OK);
    let both = json!({
        "preferred": shown(&claude, "claude-sonnet-5-5"),
        "backup": shown(&local, "qwen3-vl"),
    });
    assert_eq!(chosen, both);
    assert_eq!(workshop.invoice_models(&ada, None).await.1, both);
    assert_eq!(workshop.invoice_models(&grace, None).await.1, none);
    let cleared = json!({ "preferred": null, "backup": null });
    assert_eq!(workshop.invoice_models(&ada, Some(cleared)).await.1, none);
}

#[tokio::test]
async fn a_backup_is_a_different_model_and_never_stands_alone() {
    let db = common::database().await;
    let (workshop, ada, _, claude, local) = connected(&db.pool).await;
    let twice = json!({
        "preferred": pick(&claude, "claude-sonnet-5-5"),
        "backup": pick(&claude, "claude-sonnet-5-5"),
    });
    let (status, refused) = workshop.invoice_models(&ada, Some(twice)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(refused["error"], "Choose a different backup model.");
    let same_provider = json!({
        "preferred": pick(&claude, "claude-sonnet-5-5"),
        "backup": pick(&claude, "claude-text"),
    });
    let (status, _) = workshop.invoice_models(&ada, Some(same_provider)).await;
    assert_eq!(status, StatusCode::OK);
    // A backup left in place when the preferred model is cleared becomes the preferred one.
    let backup = json!({ "backup": pick(&local, "gpt-5") });
    workshop.invoice_models(&ada, Some(backup)).await;
    let alone = json!({ "preferred": null });
    let (_, promoted) = workshop.invoice_models(&ada, Some(alone)).await;
    assert_eq!(
        promoted,
        json!({ "preferred": shown(&local, "gpt-5"), "backup": null })
    );
}

#[tokio::test]
async fn removing_a_provider_removes_the_choices_on_it_and_promotes_the_backup() {
    let db = common::database().await;
    let (workshop, ada, _, claude, local) = connected(&db.pool).await;
    let picks = json!({
        "preferred": pick(&claude, "claude-sonnet-5-5"),
        "backup": pick(&local, "gpt-5"),
    });
    workshop.invoice_models(&ada, Some(picks)).await;
    assert_eq!(
        workshop.remove(&ada, &claude["id"]).await,
        StatusCode::NO_CONTENT
    );
    let promoted = json!({ "preferred": shown(&local, "gpt-5"), "backup": null });
    assert_eq!(workshop.invoice_models(&ada, None).await.1, promoted);
    // Connecting the same provider again brings nothing back.
    workshop.add(&ada, anthropic(Some(KEY))).await;
    assert_eq!(workshop.invoice_models(&ada, None).await.1, promoted);
    workshop.remove(&ada, &local["id"]).await;
    let none = json!({ "preferred": null, "backup": null });
    assert_eq!(workshop.invoice_models(&ada, None).await.1, none);
}

#[tokio::test]
async fn moving_a_provider_to_another_address_removes_the_choices_on_it() {
    let db = common::database().await;
    let (workshop, ada, grace, claude, local) = connected(&db.pool).await;
    let picks = json!({
        "preferred": pick(&local, "qwen3-vl"),
        "backup": pick(&claude, "claude-sonnet-5-5"),
    });
    workshop.invoice_models(&ada, Some(picks)).await;
    let graces = json!({ "preferred": pick(&local, "qwen3-vl") });
    workshop.invoice_models(&grace, Some(graces)).await;
    // A new key at the same address keeps them.
    let (status, _) = workshop
        .change(&ada, &claude["id"], anthropic(Some(KEY)))
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, kept) = workshop.invoice_models(&ada, None).await;
    assert_eq!(kept["backup"], shown(&claude, "claude-sonnet-5-5"));

    let (status, moved) = workshop
        .change(&ada, &local["id"], workshop.local("moved/v1", None))
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(moved["id"], local["id"]);
    assert_eq!(
        workshop.invoice_models(&ada, None).await.1,
        json!({ "preferred": shown(&claude, "claude-sonnet-5-5"), "backup": null })
    );
    assert_eq!(
        workshop.invoice_models(&grace, None).await.1,
        json!({ "preferred": null, "backup": null })
    );
}

#[tokio::test]
async fn a_choice_needs_a_connected_provider_and_a_model_name() {
    let db = common::database().await;
    let (workshop, ada, _, claude, _) = connected(&db.pool).await;
    let gone = json!({ "id": uuid::Uuid::new_v4().to_string() });
    for (picks, why) in [
        (
            json!({ "preferred": pick(&gone, "m") }),
            "This provider is not connected. Choose a model from a connected one.",
        ),
        (
            json!({ "preferred": pick(&claude, "  ") }),
            "Choose a model from the provider's list.",
        ),
        (
            json!({ "preferred": pick(&claude, "a\nb") }),
            "Choose a model from the provider's list.",
        ),
        (
            json!({ "preferred": pick(&claude, &"m".repeat(201)) }),
            "Choose a model from the provider's list.",
        ),
    ] {
        let (status, refused) = workshop.invoice_models(&ada, Some(picks)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(refused["error"], why);
    }
    let stray = json!({ "preferred": null, "other": 1 });
    assert_eq!(
        workshop.invoice_models(&ada, Some(stray)).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        workshop.invoice_models("", None).await.0,
        StatusCode::UNAUTHORIZED
    );
    let picks = json!({ "preferred": pick(&claude, "m") });
    assert_eq!(
        workshop.invoice_models("", Some(picks)).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (_, chosen) = workshop.invoice_models(&ada, None).await;
    assert_eq!(chosen["preferred"], Value::Null);
}

#[tokio::test]
async fn a_choice_is_never_served_by_another_profiles_provider() {
    let db = common::database().await;
    let (workshop, ada, grace, claude, local) = connected(&db.pool).await;
    let (status, refused) = workshop
        .invoice_models(
            &grace,
            Some(json!({ "preferred": pick(&claude, "claude-sonnet-5-5") })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        refused["error"],
        "This provider is not connected. Choose a model from a connected one."
    );
    let picks = json!({ "preferred": pick(&local, "qwen3-vl") });
    let (_, chosen) = workshop.invoice_models(&grace, Some(picks)).await;
    assert_eq!(chosen["preferred"], shown(&local, "qwen3-vl"));

    let adas = json!({ "preferred": pick(&claude, "claude-sonnet-5-5") });
    workshop.invoice_models(&ada, Some(adas)).await;
    workshop.remove(&ada, &claude["id"]).await;
    workshop.add(&grace, anthropic(Some(KEY))).await;
    let (_, chosen) = workshop.invoice_models(&ada, None).await;
    assert_eq!(chosen["preferred"], Value::Null);
}

#[tokio::test]
async fn a_choice_stays_with_the_workshops_service_or_the_persons_own() {
    let db = common::database().await;
    let (workshop, ada, _, _, local) = connected(&db.pool).await;
    let (_, own) = workshop.add(&ada, workshop.local("v1", Some(KEY))).await;
    assert_eq!(own["address"], local["address"]);
    let picks = json!({
        "preferred": pick(&local, "qwen3-vl"),
        "backup": pick(&own, "qwen3-vl"),
    });
    let (status, chosen) = workshop.invoice_models(&ada, Some(picks)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(chosen["preferred"], shown(&local, "qwen3-vl"));
    assert_eq!(chosen["backup"], shown(&own, "qwen3-vl"));

    // Removing the workshop's service leaves the person's own at the same address.
    workshop.remove(&ada, &local["id"]).await;
    assert_eq!(
        workshop.invoice_models(&ada, None).await.1,
        json!({ "preferred": shown(&own, "qwen3-vl"), "backup": null })
    );
}

#[tokio::test]
async fn removing_a_profile_removes_its_connections_and_keeps_everyone_elses() {
    let db = common::database().await;
    let (workshop, _, grace, claude, local) = connected(&db.pool).await;
    let (_, graces) = workshop.add(&grace, anthropic(Some(KEY))).await;
    let picks = json!({
        "preferred": pick(&graces, "claude-sonnet-5-5"),
        "backup": pick(&local, "qwen3-vl"),
    });
    let (_, chosen) = workshop.invoice_models(&grace, Some(picks)).await;
    sqlx::query("delete from profiles where name = 'Ada'")
        .execute(&db.pool)
        .await
        .expect("remove Ada");
    let kept: Vec<uuid::Uuid> =
        sqlx::query_scalar("select id from ai_providers order by created_at")
            .fetch_all(&db.pool)
            .await
            .expect("read providers");
    let id = |provider: &Value| provider["id"].as_str().and_then(|id| id.parse().ok());
    assert!(!kept.contains(&id(&claude).expect("an id")));
    assert_eq!(workshop.listed(&grace).await, vec![local, graces]);
    assert_eq!(workshop.invoice_models(&grace, None).await.1, chosen);
}

#[tokio::test]
async fn changes_to_different_roles_at_once_keep_both() {
    let db = common::database().await;
    let (workshop, ada, _, claude, local) = connected(&db.pool).await;
    let first = json!({ "preferred": pick(&claude, "claude-sonnet-5-5") });
    workshop.invoice_models(&ada, Some(first)).await;
    for round in 0..8 {
        let model = format!("qwen-{round}");
        let preferred = json!({ "preferred": pick(&claude, &format!("claude-{round}")) });
        let backup = json!({ "backup": pick(&local, &model) });
        let (one, other) = tokio::join!(
            workshop.invoice_models(&ada, Some(preferred)),
            workshop.invoice_models(&ada, Some(backup)),
        );
        assert_eq!((one.0, other.0), (StatusCode::OK, StatusCode::OK));
        let (_, chosen) = workshop.invoice_models(&ada, None).await;
        assert_eq!(
            chosen["preferred"],
            shown(&claude, &format!("claude-{round}"))
        );
        assert_eq!(chosen["backup"], shown(&local, &model));
    }
}

#[tokio::test]
async fn a_change_waits_for_a_move_running_at_the_same_time_and_keeps_none_of_its_choices() {
    let db = common::database().await;
    let (workshop, ada, _, claude, local) = connected(&db.pool).await;
    let picks = json!({
        "preferred": pick(&local, "qwen3-vl"),
        "backup": pick(&claude, "claude-sonnet-5-5"),
    });
    workshop.invoice_models(&ada, Some(picks)).await;
    let id: uuid::Uuid = local["id"]
        .as_str()
        .and_then(|id| id.parse().ok())
        .expect("an id");
    // A move of the local service holds its row and has removed the choices on it, not yet committed.
    let mut moving = db.pool.begin().await.expect("begin a move");
    for step in [
        "select 1 from ai_providers where id = $1 for update",
        "delete from ai_model_choices where provider_id = $1",
    ] {
        sqlx::query(step)
            .bind(id)
            .execute(&mut *moving)
            .await
            .expect("move");
    }
    let finish = async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        moving.commit().await.expect("finish the move");
    };
    let backup = json!({ "backup": pick(&claude, "claude-haiku-5-5") });
    let ((status, chosen), ()) = tokio::join!(workshop.invoice_models(&ada, Some(backup)), finish);
    assert_eq!(status, StatusCode::OK);
    // The move took the preferred model, so the kept backup is the preferred one now.
    assert_eq!(
        chosen,
        json!({
            "preferred": shown(&claude, "claude-sonnet-5-5"),
            "backup": shown(&claude, "claude-haiku-5-5"),
        })
    );
}
