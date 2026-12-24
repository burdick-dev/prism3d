//! A Member's plan is neither a measurement nor a stop signal (ADR 0028).

mod observed;

use super::*;
use chrono::{DateTime, Utc};
use filament_service::Database;
use uuid::Uuid;

const ASSISTED: &str = "/api/filament/assisted-drying";

fn plan(spools: &[&str]) -> Value {
    json!({"spools": spools, "target_temperature_celsius": 55, "target_hours": 1.5})
}

fn finish_body(session: &Value) -> Value {
    json!({"revision": session["revision"]})
}

fn assert_plan(record: &Value, peak: Option<f64>) {
    assert_eq!(record["target_temperature_celsius"], 55);
    assert_eq!(record["target_seconds"], 5400);
    assert_eq!(record.get("peak_temperature_celsius"), Some(&json!(peak)));
}

impl Dryer {
    fn start_url(&self) -> String {
        self.service.url(&format!("{ASSISTED}/{}", self.code))
    }

    async fn start_plan(&self, member: &Client, form: &Value) -> Uuid {
        let created = expect(member.post(self.start_url()).json(form), 201).await;
        serde_json::from_value(created["id"].clone()).expect("session id")
    }

    // Move the active timer and its participants together, before replaying any readings.
    async fn backdate(&self, id: Uuid, start: i64, spools: u64) {
        let start = self.at(start);
        let updated = match &self.service.pool {
            Database::Postgres(pool) => sqlx::query(
                "with timer as (
                     update dryer_sessions set started_at = $2
                     where id = $1 and active and ended_at is null returning id
                 )
                 update assisted_visits set arrived_at = $2
                 where session_id in (select id from timer) and left_at is null",
            )
            .bind(id)
            .bind(start)
            .execute(pool)
            .await
            .unwrap()
            .rows_affected(),
            Database::Sqlite(pool) => {
                // SQLite cannot put an UPDATE inside the CTE.
                let start = fixture::sqlite_time(start);
                let mut tx = pool.begin_with("BEGIN IMMEDIATE").await.unwrap();
                let timer = sqlx::query(
                    "update dryer_sessions set started_at = $2
                     where id = $1 and active and ended_at is null",
                )
                .bind(id)
                .bind(&start)
                .execute(&mut *tx)
                .await
                .unwrap();
                assert_eq!(timer.rows_affected(), 1);

                let visits = sqlx::query(
                    "update assisted_visits set arrived_at = $2
                     where session_id = $1 and left_at is null",
                )
                .bind(id)
                .bind(&start)
                .execute(&mut *tx)
                .await
                .unwrap();
                tx.commit().await.unwrap();
                visits.rows_affected()
            }
        };
        assert_eq!(updated, spools);
    }

    async fn only_session(&self, id: Uuid, status: &str) -> Value {
        let mut sessions = self.sessions().await;
        assert_eq!(sessions.len(), 1, "{sessions:?}");
        let session = sessions.pop().unwrap();
        assert_eq!(session["id"], json!(id));
        assert_eq!(session["status"], status);
        session
    }

    async fn assert_history(&self, code: &str, session: &Value) {
        let history = self.history(code).await;
        assert_eq!(history.len(), 1, "{history:?}");
        let entry = &history[0];
        assert_eq!(entry["automatic_session_id"], session["id"]);
        assert_eq!(entry["started_at"], session["started_at"]);
        assert_eq!(entry["corrected"], session["corrected"]);
        assert_eq!(entry.get("temperature_celsius"), Some(&Value::Null));
        assert_plan(entry, session["peak_temperature_celsius"].as_f64());
        let start: DateTime<Utc> = serde_json::from_value(session["started_at"].clone()).unwrap();
        let end: DateTime<Utc> = serde_json::from_value(session["ended_at"].clone()).unwrap();
        assert_duration(entry, (end - start).as_seconds_f64().round());
    }

    async fn database_time(&self) -> DateTime<Utc> {
        match &self.service.pool {
            Database::Postgres(pool) => {
                sqlx::query_scalar("select clock_timestamp()")
                    .fetch_one(pool)
                    .await
            }
            Database::Sqlite(pool) => {
                sqlx::query_scalar("select strftime('%Y-%m-%dT%H:%M:%f000Z', 'now')")
                    .fetch_one(pool)
                    .await
            }
        }
        .expect("database time")
    }

    async fn finish_plan(&self, member: &Client, active: &Value) -> Value {
        let id: Uuid = serde_json::from_value(active["id"].clone()).unwrap();
        let url = format!("{}/{id}/finish", self.start_url());
        let before = self.database_time().await;
        expect(member.post(url).json(&finish_body(active)), 204).await;
        let saved = self.only_session(id, "recorded").await;
        let end: DateTime<Utc> = serde_json::from_value(saved["ended_at"].clone()).unwrap();
        assert!((before..=self.database_time().await).contains(&end));
        assert_eq!(saved["started_at"], active["started_at"]);
        assert_eq!(saved["detected_end"], Value::Null);
        assert_ne!(saved["revision"], active["revision"]);
        assert_plan(&saved, active["peak_temperature_celsius"].as_f64());
        saved
    }
}

#[tokio::test]
async fn standalone_member_can_finish_early_without_home_assistant_but_guest_cannot() {
    let (service, person) = support::local::with_member().await;
    let dryer = Dryer::without_ha(service).await;
    let member = person.client(0);
    let guest = Client::new();
    let first = dryer.spool(None).await;
    let second = dryer.spool(None).await;
    let form = plan(&[&first, &second]);
    expect(guest.post(dryer.start_url()).json(&form), 403).await;
    let id = dryer.start_plan(&member, &form).await;
    dryer.backdate(id, -1800, 2).await;
    let active = dryer.only_session(id, "active").await;
    assert_eq!(active["started_at"], json!(dryer.at(-1800)));
    assert_eq!(active["power_interrupted"], false);
    for field in ["ended_at", "detected_start", "peak_watts", "last_reading"] {
        assert_eq!(active.get(field), Some(&Value::Null), "{field}");
    }
    assert_plan(&active, None);
    let visits = active["spools"].as_array().unwrap();
    assert_eq!(visits.len(), 2);
    for code in [&first, &second] {
        assert!(visits.contains(&json!({
            "code":code, "started_at":dryer.at(-1800), "ended_at":null
        })));
        assert!(dryer.history(code).await.is_empty());
    }
    let spool = dryer.service.url(&format!("/api/filament/spools/{first}"));
    expect(member.delete(spool), 409).await;
    let finish = format!("{}/{id}/finish", dryer.start_url());
    expect(guest.post(finish).json(&finish_body(&active)), 403).await;
    let saved = dryer.finish_plan(&member, &active).await;
    for code in [&first, &second] {
        dryer.assert_history(code, &saved).await;
    }
}

#[tokio::test]
async fn bundled_overrun_survives_restart_and_only_the_current_revision_can_finish_once() {
    let dryer = Dryer::without_ha(support::service().await).await;
    let member = workshop_client("member");
    let spool = dryer.spool(None).await;
    let form = plan(&[&spool]);
    let id = dryer.start_plan(&member, &form).await;
    dryer.backdate(id, -7200, 1).await;

    let restarted = support::service_on_shared(&dryer.service).await;
    let url = format!("http://{restarted}{}", dryer.path);
    let page = expect(member.get(url), 200).await;
    assert_eq!(page["power_linked"], false);
    let active = dryer.only_session(id, "active").await;
    assert_eq!(page["sessions"], json!([active]));
    assert_eq!(active["started_at"], json!(dryer.at(-7200)));
    assert_eq!(active["ended_at"], Value::Null);
    assert_plan(&active, None);

    let base = format!("http://{restarted}{ASSISTED}");
    let start = format!("{base}/{}", dryer.code);
    expect(member.post(&start).json(&form), 409).await;
    let finish = format!("{start}/{id}/finish");
    let stale = json!({"revision": Uuid::new_v4()});
    expect(member.post(&finish).json(&stale), 409).await;
    let review = dryer.review_url(&active);
    let edit = dryer.correction(&active, &spool, -7200, -60);
    expect(member.put(&review).json(&edit), 409).await;
    let revision = active["revision"].as_str().unwrap();
    expect(member.delete(format!("{review}?revision={revision}")), 409).await;
    assert!(dryer.history(&spool).await.is_empty());
    let saved = dryer.finish_plan(&member, &active).await;
    expect(member.post(finish).json(&finish_body(&active)), 409).await;
    dryer.assert_history(&spool, &saved).await;
}

#[tokio::test]
async fn invalid_targets_participants_or_detection_leave_no_timer() {
    let dryer = Dryer::without_ha(support::service().await).await;
    let member = workshop_client("member");
    let code = dryer.spool(None).await;
    for (field, value, status) in [
        ("spools", json!([]), 422),
        ("spools", json!([code, code]), 422),
        ("spools", json!([code, "00000"]), 404),
        ("target_temperature_celsius", json!(0), 422),
        ("target_temperature_celsius", json!(55.5), 422),
        ("target_temperature_celsius", json!(151), 422),
        ("target_hours", json!(0), 422),
        ("target_hours", json!(168.1), 422),
        ("detected_id", json!(Uuid::new_v4()), 409),
    ] {
        let mut form = plan(&[&code]);
        form[field] = value;
        expect(member.post(dryer.start_url()).json(&form), status).await;
    }
    assert!(dryer.sessions().await.is_empty());
    assert!(dryer.history(&code).await.is_empty());
}
