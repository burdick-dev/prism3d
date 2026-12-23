//! A single-track H.264 sender. All ICE, DTLS and SRTP traffic stays on loopback.
use std::time::{Duration, Instant};

use bytes::BytesMut;
use rtc::media::io::h26x_reader::H26xSampleReader;
use rtc::media_stream::MediaStreamTrack;
use rtc::peer_connection::configuration::media_engine::{MIME_TYPE_H264, MediaEngine};
use rtc::peer_connection::event::RTCPeerConnectionEvent;
use rtc::peer_connection::sdp::RTCSessionDescription;
use rtc::peer_connection::state::RTCPeerConnectionState;
use rtc::peer_connection::transport::RTCIceCandidateInit;
use rtc::peer_connection::{RTCPeerConnection, RTCPeerConnectionBuilder};
use rtc::rtp::{self, packetizer::Packetizer};
use rtc::rtp_transceiver::RTCRtpSenderId;
use rtc::rtp_transceiver::rtp_sender::*;
use rtc::sansio::Protocol;
use rtc::shared::{TaggedBytesMut, TransportContext, TransportProtocol};
use tokio::net::UdpSocket;

const SSRC: u32 = 0x5052_4933;
const CLIP: &[u8] =
    include_bytes!("../../../../../apps/printers/service/tests/fixtures/camera.h264");

/// A loopback origin is allowed to serve UDP only on its own HTTP port.
pub(super) async fn serve(router: axum::Router) -> (std::net::SocketAddr, UdpSocket) {
    for _ in 0..10 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        if let Ok(socket) = UdpSocket::bind(addr).await {
            tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
            return (addr, socket);
        }
    }
    panic!("no shared TCP/UDP fixture port");
}

/// The name and value of an SDP attribute line, which is `a=name` or `a=name:value`.
fn attribute(line: &str) -> Option<(&str, &str)> {
    let attribute = line.strip_prefix("a=")?.trim_end();
    Some(attribute.split_once(':').unwrap_or((attribute, "")))
}

pub(super) struct Camera {
    pc: RTCPeerConnection,
    sender: RTCRtpSenderId,
    pub(super) socket: UdpSocket,
    payload: u8,
}

impl Camera {
    pub fn new(streamer: bool, socket: UdpSocket) -> Self {
        let port = socket.local_addr().unwrap().port();
        let codec = RTCRtpCodec {
            mime_type: MIME_TYPE_H264.into(),
            clock_rate: 90_000,
            sdp_fmtp_line: "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42e01f"
                .into(),
            rtcp_feedback: vec![RTCPFeedback {
                typ: "nack".into(),
                parameter: "pli".into(),
            }],
            ..Default::default()
        };
        let mut media = MediaEngine::default();
        let video = RtpCodecKind::Video;
        let payload = if streamer { 96 } else { 102 };
        let params = RTCRtpCodecParameters {
            rtp_codec: codec.clone(),
            payload_type: payload,
        };
        media.register_codec(params, video).unwrap();
        let mut pc = RTCPeerConnectionBuilder::new()
            .with_media_engine(media)
            .build(Instant::now())
            .unwrap();
        let encoding = RTCRtpEncodingParameters {
            active: true,
            rtp_coding_parameters: RTCRtpCodingParameters {
                ssrc: Some(SSRC),
                ..Default::default()
            },
            codec,
            ..Default::default()
        };
        let track = MediaStreamTrack::new(
            "cam".into(),
            "video".into(),
            "chamber".into(),
            video,
            vec![encoding],
        );
        let sender = pc.add_track(track).unwrap();
        // The paxx service offers a data channel even for keepAlive:false.
        if streamer {
            pc.create_data_channel("keepalive", None).unwrap();
        }
        pc.add_local_candidate(RTCIceCandidateInit {
            candidate: format!("1 1 udp 2130706431 127.0.0.1 {port} typ host"),
            ..Default::default()
        })
        .unwrap();
        pc.add_local_candidate(Default::default()).unwrap();
        Self {
            pc,
            sender,
            socket,
            payload,
        }
    }

    fn local(&mut self, description: RTCSessionDescription) -> String {
        self.pc
            .set_local_description(Instant::now(), description)
            .unwrap();
        // rtc emits both RTP and RTCP components even with rtcp-mux.
        let sdp = self.pc.local_description().unwrap().sdp;
        sdp.split_inclusive('\n')
            .filter(|line| match attribute(line) {
                Some(("candidate", candidate)) => candidate.split_whitespace().nth(1) == Some("1"),
                _ => true,
            })
            .collect()
    }

    pub fn offer(&mut self, early: bool) -> String {
        let offer = self.pc.create_offer(None).unwrap();
        let sdp = self.local(offer);
        if !early {
            return sdp;
        }
        sdp.split_inclusive('\n')
            .filter(|line| {
                attribute(line)
                    .is_none_or(|(name, _)| name != "candidate" && name != "end-of-candidates")
            })
            .collect()
    }

    pub fn accept(&mut self, sdp: String) {
        let answer = RTCSessionDescription::answer(sdp).unwrap();
        self.pc
            .set_remote_description(Instant::now(), answer)
            .unwrap();
    }

    pub fn answer(&mut self, sdp: String) -> String {
        let offer = RTCSessionDescription::offer(sdp).unwrap();
        self.pc
            .set_remote_description(Instant::now(), offer)
            .unwrap();
        let answer = self.pc.create_answer(None).unwrap();
        self.local(answer)
    }

    fn events(&mut self, connected: &mut bool) {
        while let Some(event) = self.pc.poll_event() {
            if let RTCPeerConnectionEvent::OnConnectionStateChangeEvent(state) = event {
                assert_ne!(state, RTCPeerConnectionState::Failed);
                *connected = state == RTCPeerConnectionState::Connected;
            }
        }
    }

    pub async fn stream(mut self) {
        let local_addr = self.socket.local_addr().unwrap();
        let mut buf = [0; 2048];
        let mut connected = false;
        let mut tick = tokio::time::interval(Duration::from_millis(40));
        // A small MTU makes even the fixture's tiny IDRs exercise FU-A after STAP-A.
        let mut packets = rtp::packetizer::new_packetizer(
            Instant::now(),
            512,
            self.payload,
            SSRC,
            Box::<rtp::codec::h264::H264Payloader>::default(),
            Box::new(rtp::sequence::new_fixed_sequencer(1)),
            90_000,
        );
        let mut clip = H26xSampleReader::new(CLIP, CLIP.len(), false);
        let samples: Vec<_> = std::iter::from_fn(|| clip.next_sample().ok()).collect();
        assert!(samples.iter().any(|sample| sample.timed));
        let mut samples = samples.iter().cycle();
        loop {
            while let Some(out) = self.pc.poll_write() {
                assert!(out.transport.peer_addr.ip().is_loopback());
                self.socket
                    .send_to(&out.message, out.transport.peer_addr)
                    .await
                    .unwrap();
            }
            self.events(&mut connected);
            while self.pc.poll_read().is_some() {}
            let deadline = self
                .pc
                .poll_timeout()
                .unwrap_or_else(|| Instant::now() + Duration::from_secs(10));
            tokio::select! {
                _ = tokio::time::sleep_until(deadline.into()) => self.pc.handle_timeout(Instant::now()).unwrap(),
                received = self.socket.recv_from(&mut buf) => {
                    let (n, peer_addr) = received.unwrap();
                    self.pc.handle_read(TaggedBytesMut {
                        now: Instant::now(),
                        transport: TransportContext {
                            local_addr, peer_addr, ecn: None, transport_protocol: TransportProtocol::UDP,
                        },
                        message: BytesMut::from(&buf[..n]),
                    }).unwrap();
                }
                _ = tick.tick(), if connected => {
                    let mut sender = self.pc.rtp_sender(self.sender).unwrap();
                    for sample in samples.by_ref() {
                        let step = if sample.timed { 3600 } else { 0 };
                        for packet in packets.packetize(Instant::now(), &sample.data, step).unwrap() {
                            sender.write_rtp(Instant::now(), packet).unwrap();
                        }
                        if sample.timed { break; }
                    }
                }
            }
        }
    }
}
