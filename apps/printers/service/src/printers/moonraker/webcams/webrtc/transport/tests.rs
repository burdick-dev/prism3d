use super::super::Endpoint;
use super::*;
use axum::{Json, Router, http::StatusCode, response::IntoResponse, routing::post};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

#[path = "../../../../../../../../../crates/prism3d/tests/moonraker/webrtc/peer.rs"]
mod sender;

type Post = (String, oneshot::Sender<axum::response::Response>);

async fn fixture() -> (SocketAddr, UdpSocket, mpsc::Receiver<Post>) {
    let (tx, rx) = mpsc::channel::<Post>(2);
    let router = Router::new().route(
        "/cam",
        post(move |body: String| async move {
            let (reply, response) = oneshot::channel();
            tx.send((body, reply)).await.unwrap();
            response.await.unwrap()
        }),
    );
    let (addr, socket) = sender::serve(router).await;
    (addr, socket, rx)
}

/// The port of the first ICE candidate an answer offers.
fn candidate_port(sdp: &str) -> u16 {
    let session = sdp_types::Session::parse(sdp.as_bytes()).unwrap();
    let candidate = session
        .attributes
        .iter()
        .chain(session.medias.iter().flat_map(|media| &media.attributes))
        .find(|attribute| attribute.attribute == "candidate")
        .unwrap();
    let fields: Vec<_> = candidate.value.as_deref().unwrap().split(' ').collect();
    fields[5].parse().unwrap()
}

#[tokio::test]
async fn an_early_offer_waits_for_authenticated_ice_before_playing_and_stops_on_close() {
    let (addr, socket, mut posts) = fixture().await;
    let mut camera = sender::Camera::new(true, socket);
    let signal = Endpoint::CameraStreamer(format!("http://{addr}/cam"))
        .open(addr.ip())
        .unwrap();
    let session = async {
        let (_, reply) = posts.recv().await.unwrap();
        let offer = json!({"type":"offer","id":"cam","sdp":camera.offer(true)});
        reply.send(Json(offer).into_response()).unwrap();
        let (body, reply) = posts.recv().await.unwrap();
        let answer: Value = serde_json::from_str(&body).unwrap();
        let sdp = answer["sdp"].as_str().unwrap();
        camera.accept(sdp.to_owned());
        let port = candidate_port(sdp);
        let destination = (addr.ip(), port);
        // Queue noise and a STUN binding request with no credentials before
        // the real peer starts ICE. Neither may select a remote or get a reply.
        camera
            .socket
            .send_to(b"not ICE", destination)
            .await
            .unwrap();
        let mut request = [0; 20];
        request[1] = 1;
        request[4..8].copy_from_slice(&0x2112_a442_u32.to_be_bytes());
        camera.socket.send_to(&request, destination).await.unwrap();
        reply.send(Json(json!({})).into_response()).unwrap();
        camera.stream().await;
    };
    let playback = async {
        let mut connection = Connection::connect(signal, addr).await.unwrap();
        let feed = Feed::new();
        let mut buf = vec![0; 65536];
        connection.frame(&feed, &mut buf).await.unwrap();
        assert!(feed.showing());
        connection.session.pc.close().unwrap();
        assert_eq!(
            connection.frame(&feed, &mut buf).await,
            Err(Failure::Unreachable)
        );
    };
    tokio::select! {
        () = session => panic!("camera stopped"),
        () = playback => {},
        () = tokio::time::sleep(FRAME_WAIT) => panic!("no playable video after ICE"),
    }
}

async fn answer(socket: UdpSocket, mut posts: mpsc::Receiver<Post>) -> sender::Camera {
    let mut camera = sender::Camera::new(false, socket);
    let (body, reply) = posts.recv().await.unwrap();
    let headers = [("content-type", "application/sdp")];
    let answer = (StatusCode::CREATED, headers, camera.answer(body));
    reply.send(answer.into_response()).unwrap();
    camera
}

#[tokio::test]
async fn a_disconnected_media_socket_fails_before_the_frame_deadline() {
    let (addr, socket, posts) = fixture().await;
    let signal = Endpoint::Whep(format!("http://{addr}/cam"))
        .open(addr.ip())
        .unwrap();
    let (connection, _camera) = timeout(FRAME_WAIT, async {
        tokio::join!(Connection::connect(signal, addr), answer(socket, posts))
    })
    .await
    .unwrap();
    let mut connection = connection.unwrap();
    // Simulate loss of the connected UDP socket after successful signaling.
    // The first ICE send must fail, not silently wait for video or try another peer.
    connection.socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let feed = Feed::new();
    let mut buffer = [0; 2048];
    let result = timeout(FRAME_WAIT / 2, connection.frame(&feed, &mut buffer))
        .await
        .unwrap();
    assert_eq!(result, Err(Failure::Unreachable));
    assert!(!feed.showing());
}

#[tokio::test]
async fn a_whep_answer_without_video_does_not_keep_the_feed_alive() {
    let (addr, socket, posts) = fixture().await;
    let endpoint = Endpoint::Whep(format!("http://{addr}/cam"));
    let feed = Feed::new();
    let stalled = async {
        let camera = answer(socket, posts).await;
        // Wait for the first real ICE check before advancing the media deadline.
        let mut buffer = [0; 2048];
        let (size, _) = camera.socket.recv_from(&mut buffer).await.unwrap();
        assert!(rtc::stun::message::is_stun_message(&buffer[..size]));
        tokio::time::pause();
        tokio::time::advance(FRAME_WAIT).await;
        camera
    };
    let (failure, _camera) = timeout(FRAME_WAIT * 2, async {
        tokio::join!(endpoint.read(addr.ip(), &feed), stalled)
    })
    .await
    .unwrap();
    assert_eq!(failure, Failure::Unreachable);
    assert!(!feed.showing());
    assert!(feed.still().is_none());
}
