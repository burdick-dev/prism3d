//! A private WebSocket fixture for both direct Core and Supervisor.
//! Identity commands must still succeed while sensor traffic fails.

use axum::extract::ws::{Message, WebSocket};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::sync::watch;

#[derive(Clone)]
pub struct Sensors {
    pub online: Arc<AtomicBool>,
    pub watts: watch::Sender<&'static str>,
    pub reject_ping: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
    pub waiting: Arc<tokio::sync::Notify>,
    pub resume: Arc<tokio::sync::Notify>,
}

impl Default for Sensors {
    fn default() -> Self {
        Self {
            online: Arc::new(AtomicBool::new(true)),
            watts: watch::channel("0").0,
            reject_ping: Arc::default(),
            paused: Arc::default(),
            waiting: Arc::default(),
            resume: Arc::default(),
        }
    }
}

impl Sensors {
    pub async fn serve(&self, mut socket: WebSocket, token: &str, accounts: impl Fn() -> Value) {
        if !send(&mut socket, json!({"type":"auth_required"})).await {
            return;
        }
        let Some(auth) = receive(&mut socket).await else {
            return;
        };
        if auth != json!({"type":"auth","access_token":token}) {
            send(&mut socket, json!({"type":"auth_invalid"})).await;
            return;
        }
        if !send(&mut socket, json!({"type":"auth_ok"})).await {
            return;
        }
        let mut watts = self.watts.subscribe();
        let mut subscription = None;
        loop {
            let reply = tokio::select! {
                command = receive(&mut socket) => {
                    let Some(command) = command else { return };
                    let id = command["id"].clone();
                    match command["type"].as_str().unwrap() {
                        "config/auth/list" => result(id,accounts()),
                        _ if !self.online.load(Ordering::SeqCst) => return,
                        "ping" if self.reject_ping.load(Ordering::SeqCst) => json!({"id":id,"type":"auth_invalid"}),
                        "ping" => json!({"id":id,"type":"pong"}),
                        "subscribe_events" => {
                            assert_eq!(command["event_type"],"state_changed");
                            subscription = Some(id.clone());
                            result(id,Value::Null)
                        }
                        kind => {
                            if kind == "get_states" && self.paused.swap(false, Ordering::SeqCst) {
                                self.waiting.notify_one();
                                self.resume.notified().await;
                            }
                            result(id,self.snapshot(kind))
                        },
                    }
                }
                changed = watts.changed(), if subscription.is_some() => {
                    if changed.is_err() || !self.online.load(Ordering::SeqCst) { return; }
                    json!({"type":"event","id":subscription,"event":{
                        "event_type":"state_changed","data":{"entity_id":"sensor.watts"}
                    }})
                }
            };
            if !send(&mut socket, reply).await {
                return;
            }
        }
    }

    fn snapshot(&self, kind: &str) -> Value {
        match kind {
            "config/device_registry/list" => json!([{"id":"meter","name":"Dryer meter"}]),
            "config/area_registry/list" => json!([]),
            "config/entity_registry/list_for_display" => json!({"entities":[
                {"ei":"sensor.watts","di":"meter"}, {"ei":"sensor.energy","di":"meter"},
                {"ei":"sensor.humidity","di":"meter"}, {"ei":"sensor.hidden","di":"other"}
            ]}),
            "get_states" => json!([
                {"entity_id":"sensor.watts","state":*self.watts.borrow(),"attributes":{"device_class":"power","unit_of_measurement":"W"}},
                {"entity_id":"sensor.energy","state":"1200","attributes":{"device_class":"energy","state_class":"total_increasing","unit_of_measurement":"Wh"}},
                {"entity_id":"sensor.humidity","state":"unavailable","attributes":{"device_class":"humidity","unit_of_measurement":"%"}},
                {"entity_id":"sensor.hidden","state":"32","attributes":{"device_class":"temperature","unit_of_measurement":"°C"}}
            ]),
            _ => panic!("unexpected sensor command {kind}"),
        }
    }
}

fn result(id: Value, result: Value) -> Value {
    json!({"type":"result","id":id,"success":true,"result":result})
}

async fn send(socket: &mut WebSocket, body: Value) -> bool {
    socket
        .send(Message::Text(body.to_string().into()))
        .await
        .is_ok()
}

async fn receive(socket: &mut WebSocket) -> Option<Value> {
    let Message::Text(message) = socket.recv().await?.ok()? else {
        return None;
    };
    serde_json::from_str(&message).ok()
}

pub fn binding(discovery: &Value) -> Value {
    json!({
        "source":discovery["source"], "source_id":discovery["source_id"],
        "device_id":"meter","device_name":"Dryer meter",
        "entities":{"power":"sensor.watts","energy":"sensor.energy","humidity":"sensor.humidity"}
    })
}

pub fn request() -> Value {
    json!({"entities":["sensor.watts","sensor.energy","sensor.humidity"]})
}

pub fn check(response: &Value) {
    assert_eq!(response["source"], "");
    assert_eq!(
        response["readings"],
        json!({
            "sensor.watts":{"state":"0","kind":"power","unit":"W"},
            "sensor.energy":{"state":"1.2","kind":"energy","unit":"kWh"}
        })
    );
}
