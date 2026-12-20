//! Loopback TLS broker with a fake printer attached to the request and report topics.

use std::collections::HashMap;
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use rumqttd::{
    Broker, Config, ConnectionSettings, Notification, RouterConfig, ServerSettings, TlsConfig,
    local::{LinkError, LinkTx},
};
use serde_json::Value;

type LinkResult<T> = Result<T, Box<LinkError>>;

pub fn broker(
    serial: &str,
    code: &str,
    answer: impl Fn(&Value) -> Vec<Value> + Send + 'static,
) -> String {
    let (address, broker) = setup(serial, code);
    serve_broker(address, serial, broker, answer);
    address.to_string()
}

#[allow(dead_code)] // A few test binaries reuse just `broker`.
pub fn reporting_broker(
    serial: &str,
    code: &str,
    answer: impl Fn(&Value) -> Vec<Value> + Send + 'static,
) -> LinkResult<(String, impl FnMut(Value) -> LinkResult<()>)> {
    let (address, broker) = setup(serial, code);
    let (mut updates, _) = broker.link("printer-updates").map_err(Box::new)?;
    let topic = format!("device/{serial}/report");
    serve_broker(address, serial, broker, answer);
    Ok((address.to_string(), move |report| {
        publish(&mut updates, &topic, 0, &report)
    }))
}

fn setup(serial: &str, code: &str) -> (SocketAddr, Broker) {
    // rumqttd uses ServerConfig::builder(), but tests link both AWS-LC and ring.
    // Parallel fixtures may have already installed the process-wide default.
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let directory = std::env::temp_dir().join(format!("prism3d-bambu-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&directory).unwrap();
    let certificate = test_support::bambu_ca().issue(serial);
    let (cert, key) = (directory.join("cert.pem"), directory.join("key.pem"));
    std::fs::write(&cert, certificate.cert.pem()).unwrap();
    std::fs::write(&key, certificate.signing_key.serialize_pem()).unwrap();
    let broker = Broker::new(config(port, code, &cert, &key));
    (SocketAddr::from(([127, 0, 0, 1], port)), broker)
}

fn serve_broker(
    address: SocketAddr,
    serial: &str,
    mut broker: Broker,
    answer: impl Fn(&Value) -> Vec<Value> + Send + 'static,
) {
    let (mut tx, mut rx) = broker.link("printer").unwrap();
    std::thread::spawn(move || broker.start().unwrap());
    tx.subscribe(format!("device/{serial}/request")).unwrap();
    let topic = format!("device/{serial}/report");
    std::thread::spawn(move || {
        while let Ok(notification) = rx.recv() {
            let Some(Notification::Forward(forward)) = notification else {
                continue;
            };
            let Ok(request) = serde_json::from_slice::<Value>(&forward.publish.payload) else {
                continue;
            };
            for (n, report) in answer(&request).into_iter().enumerate() {
                publish(&mut tx, &topic, n, &report).unwrap();
            }
        }
    });
    wait_until_listening(address);
}

fn wait_until_listening(address: SocketAddr) {
    // rumqttd binds on its own thread. A first connection before that fails rather than
    // waiting for a report, even though the local request subscription is already queued.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match TcpStream::connect_timeout(&address, Duration::from_millis(100)) {
            Ok(_) => return,
            Err(error) => assert!(
                Instant::now() < deadline,
                "simulated Bambu broker did not listen on {address}: {error}"
            ),
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn publish(tx: &mut LinkTx, topic: &str, n: usize, report: &Value) -> LinkResult<()> {
    // The printer takes a moment to gather its full report.
    if n > 0 {
        std::thread::sleep(Duration::from_millis(300));
    }
    tx.publish(topic.to_owned(), report.to_string())
        .map_err(Box::new)?;
    Ok(())
}

fn config(port: u16, code: &str, cert: &std::path::Path, key: &std::path::Path) -> Config {
    let connections = ConnectionSettings {
        connection_timeout_ms: 60_000,
        max_payload_size: 5 * 1024 * 1024,
        max_inflight_count: 100,
        auth: Some(HashMap::from([("bblp".to_string(), code.to_string())])),
        external_auth: None,
        dynamic_filters: true,
    };
    let server = ServerSettings {
        name: "bambu".to_string(),
        listen: SocketAddr::from(([127, 0, 0, 1], port)),
        tls: Some(TlsConfig::Rustls {
            capath: None,
            certpath: cert.display().to_string(),
            keypath: key.display().to_string(),
        }),
        next_connection_delay_ms: 1,
        connections,
    };
    Config {
        id: 0,
        router: RouterConfig {
            max_connections: 16,
            max_outgoing_packet_count: 200,
            max_segment_size: 100 * 1024 * 1024,
            max_segment_count: 10,
            custom_segment: None,
            initialized_filters: None,
            shared_subscriptions_strategy: Default::default(),
        },
        v4: Some(HashMap::from([("bambu".to_string(), server)])),
        v5: None,
        ws: None,
        cluster: None,
        console: None,
        bridge: None,
        prometheus: None,
        metrics: None,
    }
}
