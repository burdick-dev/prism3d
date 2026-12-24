//! Exercise the actual authorized HTTP → printer session → TLS MQTT path.

use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use reqwest::{Response, StatusCode, header};
use serde_json::{Value, json};
use tokio::sync::{Notify, oneshot};
use uuid::Uuid;

use super::{App, CODE, common, mqtt, post};

const SERIAL: &str = "22ETEST0000001";
const RUNOUT: u32 = 0x0700_8011;
const EXTRUSION: u32 = 0x07FF_8007;

type Gate = (oneshot::Sender<()>, mpsc::Receiver<()>);

struct Device {
    print: Mutex<Value>,
    requests: Mutex<Vec<Value>>,
    received: Notify,
    gate: Mutex<Option<Gate>>,
}

impl Device {
    fn new(code: u32) -> Self {
        Self {
            print: Mutex::new(json!({
                "command":"push_status", "fun":"41C18FFF", "gcode_state":"PAUSE",
                "job_id":"1234567", "task_id":"999", "subtask_name":"Benchy", "job_attr":0,
                "print_error":code, "hms":[], "home_flag":0,
            })),
            requests: Mutex::default(),
            received: Notify::new(),
            gate: Mutex::default(),
        }
    }

    fn answer(&self, request: &Value) -> Vec<Value> {
        if request["pushing"]["command"] == "pushall" {
            if let Some((arrived, release)) = self.gate.lock().unwrap().take() {
                let _ = arrived.send(());
                release.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            return vec![json!({"print":self.print.lock().unwrap().clone()})];
        }
        self.requests.lock().unwrap().push(request.clone());
        self.received.notify_waiters();
        if request["print"]["command"] == "resume" {
            let mut print = self.print.lock().unwrap();
            print["gcode_state"] = json!("RUNNING");
            print["print_error"] = json!(0);
            return vec![json!({"print":{"gcode_state":"RUNNING","print_error":0}})];
        }
        // The printer may keep reporting the same AMS prompt, without acknowledging the request.
        Vec::new()
    }

    async fn wait_for_request(&self) -> Vec<Value> {
        loop {
            let received = self.received.notified();
            let requests = self.requests.lock().unwrap().clone();
            if !requests.is_empty() {
                return requests;
            }
            received.await;
        }
    }
}

struct Workshop {
    db: common::Database,
    app: App,
    printer: String,
    address: String,
    admin: Uuid,
    cookie: String,
    provider: Uuid,
    device: Arc<Device>,
}

impl Workshop {
    async fn start(code: u32) -> Self {
        let db = common::database().await;
        let provider = common::test_provider();
        let provider_id = provider.id;
        let app = common::serve_with(
            &db,
            common::Options {
                providers: vec![provider],
                ..common::Options::default()
            },
        )
        .await;
        let admin = common::add_profile(&db.host_pool, "Ada").await;
        sqlx::query("update profiles set workshop_role='admin' where id=$1")
            .bind(admin)
            .execute(&db.host_pool)
            .await
            .unwrap();
        let cookie = common::profile_cookie(&db.host_pool, provider_id, admin).await;
        let device = Arc::new(Device::new(code));
        let peer = device.clone();
        let address = mqtt::broker(SERIAL, CODE, move |request| peer.answer(request));
        let registered = post(&app, "", json!({
            "name":"Atlas", "model":"bambu-p2s", "address":address, "serial":SERIAL, "token":CODE,
        })).await.unwrap();
        let status = registered.status();
        let registered = registered.json::<Value>().await.unwrap();
        assert_eq!(
            status,
            StatusCode::CREATED,
            "register simulated Bambu: {registered}"
        );
        let printer = registered["id"].as_str().unwrap().to_owned();
        super::listed_when(&app, |view| view["job_state"] == "paused").await;
        Self {
            db,
            app,
            printer,
            address,
            admin,
            cookie,
            provider: provider_id,
            device,
        }
    }

    fn url(&self) -> String {
        format!("{}/api/printers/{}/recovery", self.app.url, self.printer)
    }

    async fn status(&self, refresh: bool) -> Value {
        let response = common::client()
            .get(self.url())
            .query(&[("refresh", refresh)])
            .header(header::COOKIE, &self.cookie)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        response.json().await.unwrap()
    }

    async fn requests(&self) -> Vec<Value> {
        tokio::time::timeout(Duration::from_secs(3), self.device.wait_for_request())
            .await
            .expect("control reached loopback broker")
    }
}

async fn send(url: String, cookie: String, offer: Value, action: &str) -> Response {
    common::client()
        .post(url)
        .header(header::COOKIE, cookie)
        .json(&json!({"offer":offer,"action":action}))
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn recovery_resume_needs_an_operator_and_uses_the_native_job_not_the_task() {
    let workshop = Workshop::start(RUNOUT).await;
    let offer = workshop.status(false).await;
    assert_eq!(offer["state"], "offered");
    assert_eq!(offer["code"], "0700-8011");
    assert_eq!(offer["actions"], json!(["refill_resume"]));
    let member = common::session_cookie(&workshop.db.host_pool, workshop.provider).await;
    for (cookie, status) in [
        ("".into(), StatusCode::UNAUTHORIZED),
        (member, StatusCode::FORBIDDEN),
    ] {
        let read = common::client()
            .get(workshop.url())
            .header(header::COOKIE, &cookie)
            .send()
            .await
            .unwrap();
        assert_eq!(read.status(), status);
        assert_eq!(
            send(
                workshop.url(),
                cookie,
                offer["offer"].clone(),
                "refill_resume"
            )
            .await
            .status(),
            status
        );
    }
    assert!(workshop.device.requests.lock().unwrap().is_empty());
    let accepted = send(
        workshop.url(),
        workshop.cookie.clone(),
        offer["offer"].clone(),
        "refill_resume",
    )
    .await;
    assert_eq!(accepted.status(), StatusCode::OK);
    assert_eq!(accepted.json::<Value>().await.unwrap()["state"], "pending");
    let requests = workshop.requests().await;
    let command = &requests[0]["print"];
    assert_eq!(command["command"], "resume");
    assert_eq!(command["job_id"], "1234567");
    assert_eq!(command["err"], RUNOUT.to_string());
    assert_eq!(command["param"], "reserve");
    assert_eq!(workshop.status(true).await["state"], "resumed");
    assert_eq!(
        send(
            workshop.url(),
            workshop.cookie.clone(),
            offer["offer"].clone(),
            "refill_resume"
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(workshop.requests().await.len(), 1);
}

#[tokio::test]
async fn recovery_reads_but_never_resends_an_unchanged_extrusion_prompt() {
    let workshop = Workshop::start(EXTRUSION).await;
    let offer = workshop.status(false).await;
    assert_eq!(
        offer["actions"],
        json!(["extruded_continue", "retry_feeding"])
    );
    let action = send(
        workshop.url(),
        workshop.cookie.clone(),
        offer["offer"].clone(),
        "retry_feeding",
    )
    .await;
    assert_eq!(action.status(), StatusCode::OK);
    assert_eq!(
        workshop.requests().await[0]["print"]["command"],
        "ams_control"
    );
    assert_eq!(workshop.status(true).await["state"], "pending");
    assert_eq!(
        send(
            workshop.url(),
            workshop.cookie.clone(),
            offer["offer"].clone(),
            "extruded_continue"
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert_eq!(workshop.requests().await.len(), 1);
}

#[tokio::test]
async fn recovery_refuses_a_prompt_that_changed_before_the_full_status_check() {
    let workshop = Workshop::start(RUNOUT).await;
    let offer = workshop.status(false).await;
    workshop.device.print.lock().unwrap()["print_error"] = json!(EXTRUSION);
    assert_eq!(
        send(
            workshop.url(),
            workshop.cookie.clone(),
            offer["offer"].clone(),
            "refill_resume"
        )
        .await
        .status(),
        StatusCode::CONFLICT
    );
    assert!(workshop.device.requests.lock().unwrap().is_empty());
    assert_eq!(workshop.status(false).await["code"], "07FF-8007");
}

#[tokio::test]
async fn recovery_refuses_a_competing_fault_in_the_same_ams_on_dispatch() {
    let workshop = Workshop::start(RUNOUT).await;
    let offer = workshop.status(false).await;
    workshop.device.print.lock().unwrap()["hms"] =
        json!([{"attr": 0x0700_2000, "code": 0x0002_0003}]);
    let response = send(
        workshop.url(),
        workshop.cookie.clone(),
        offer["offer"].clone(),
        "refill_resume",
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(workshop.status(false).await["state"], "unavailable");
    assert!(workshop.device.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_replaced_session_still_blocks_an_uncertain_attempt_for_the_same_printer() {
    let workshop = Workshop::start(EXTRUSION).await;
    let offer = workshop.status(false).await;
    let attempted = send(
        workshop.url(),
        workshop.cookie.clone(),
        offer["offer"].clone(),
        "retry_feeding",
    )
    .await;
    assert_eq!(attempted.status(), StatusCode::OK);
    assert_eq!(workshop.requests().await.len(), 1);
    let before = super::listed_when(&workshop.app, |view| view["job_state"] == "paused").await;
    let edited = post(
        &workshop.app,
        &format!("/{}", workshop.printer),
        json!({"name":"Atlas","model":"bambu-p2s","address":workshop.address,
            "connection_revision":before["connection_revision"],"bambu_controls":"verified"}),
    )
    .await
    .unwrap();
    assert_eq!(edited.status(), StatusCode::NO_CONTENT);
    let after = super::listed_when(&workshop.app, |view| {
        view["job_state"] == "paused"
            && view["connection_revision"] != before["connection_revision"]
    })
    .await;
    assert_ne!(after["connection_revision"], before["connection_revision"]);
    let checked = workshop.status(true).await;
    assert_eq!(checked["state"], "not_confirmed");
    assert_eq!(checked["offer"], offer["offer"]);
    let repeated = send(
        workshop.url(),
        workshop.cookie.clone(),
        offer["offer"].clone(),
        "retry_feeding",
    )
    .await;
    assert_eq!(repeated.status(), StatusCode::CONFLICT);
    assert_eq!(workshop.requests().await.len(), 1);
}

#[tokio::test]
async fn recovery_rechecks_the_grant_after_waiting_for_the_printer() {
    let workshop = Workshop::start(RUNOUT).await;
    let offer = workshop.status(false).await;
    let (seen, waiting) = oneshot::channel();
    let (release, released) = mpsc::channel();
    *workshop.device.gate.lock().unwrap() = Some((seen, released));
    let write = tokio::spawn(send(
        workshop.url(),
        workshop.cookie.clone(),
        offer["offer"].clone(),
        "refill_resume",
    ));
    tokio::time::timeout(Duration::from_secs(3), waiting)
        .await
        .unwrap()
        .unwrap();
    sqlx::query("update profiles set access_version=access_version+1, suspended=true where id=$1")
        .bind(workshop.admin)
        .execute(&workshop.db.host_pool)
        .await
        .unwrap();
    release.send(()).unwrap();
    assert_eq!(write.await.unwrap().status(), StatusCode::FORBIDDEN);
    assert!(workshop.device.requests.lock().unwrap().is_empty());
}
