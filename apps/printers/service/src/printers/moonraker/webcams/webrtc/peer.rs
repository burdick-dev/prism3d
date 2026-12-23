//! Negotiate exactly one incoming H.264 video track. No ICE server,
//! interface enumeration, local media tracks or background socket driver.

use std::net::SocketAddr;
use std::time::Instant;

use rtc::interceptor::Registry;
use rtc::peer_connection::configuration::interceptor_registry::register_default_interceptors;
use rtc::peer_connection::configuration::media_engine::{MIME_TYPE_H264, MediaEngine};
use rtc::peer_connection::configuration::setting_engine::SettingEngineBuilder;
use rtc::peer_connection::sdp::RTCSessionDescription;
use rtc::peer_connection::transport::{CandidateConfig, CandidateHostConfig, RTCIceCandidate};
use rtc::peer_connection::{RTCPeerConnection, RTCPeerConnectionBuilder};
use rtc::rtp_transceiver::rtp_sender::{RTCRtpCodec, RTCRtpCodecParameters, RtpCodecKind};
use rtc::rtp_transceiver::{RTCRtpTransceiverDirection, RTCRtpTransceiverInit};

use super::{Error, RemoteSdp, Resource, Signaling, description::Format};

pub(super) const PROFILES: [(u8, &str); 4] = [
    (102, "42e01f"),
    (104, "42001f"),
    (106, "4d001f"),
    (108, "640032"),
];

impl From<rtc::shared::error::Error> for Error {
    fn from(_: rtc::shared::error::Error) -> Self {
        Self::Invalid
    }
}

pub(super) struct Session {
    pub pc: RTCPeerConnection,
    pub remote: Option<SocketAddr>,
    pub formats: Vec<Format>,
    _resource: Option<Resource>,
}

fn receiver() -> Result<RTCPeerConnection, Error> {
    let mut media = MediaEngine::default();
    for (pt, profile) in PROFILES {
        let codec = RTCRtpCodec {
            mime_type: MIME_TYPE_H264.to_owned(),
            clock_rate: 90_000,
            sdp_fmtp_line: format!(
                "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id={profile}"
            ),
            ..Default::default()
        };
        media.register_codec(
            RTCRtpCodecParameters {
                rtp_codec: codec,
                payload_type: pt,
            },
            RtpCodecKind::Video,
        )?;
    }
    let interceptors = register_default_interceptors(Registry::new(), &mut media)?;
    // paxx also offers a keepalive data channel. Never forward its messages.
    let settings = SettingEngineBuilder::new()
        .with_sctp_max_inbound_streams(2)
        .with_sctp_max_receive_buffer_size(65536)
        .build();
    let mut pc = RTCPeerConnectionBuilder::new()
        .with_setting_engine(settings)
        .with_media_engine(media)
        .with_interceptor_registry(interceptors)
        .build(Instant::now())?;
    pc.add_transceiver_from_kind(
        RtpCodecKind::Video,
        Some(RTCRtpTransceiverInit {
            direction: RTCRtpTransceiverDirection::Recvonly,
            ..Default::default()
        }),
    )?;
    Ok(pc)
}

fn local(pc: &mut RTCPeerConnection, addr: SocketAddr, answer: bool) -> Result<String, Error> {
    let candidate = CandidateHostConfig {
        base_config: CandidateConfig {
            network: "udp".into(),
            address: addr.ip().to_string(),
            port: addr.port(),
            component: 1,
            ..Default::default()
        },
        ..Default::default()
    }
    .new_candidate_host()?;
    pc.add_local_candidate(RTCIceCandidate::from(&candidate).to_json()?)?;
    pc.add_local_candidate(Default::default())?;
    let desc = if answer {
        pc.create_answer(None)?
    } else {
        pc.create_offer(None)?
    };
    pc.set_local_description(Instant::now(), desc)?;
    Ok(pc.local_description().ok_or(Error::Invalid)?.sdp)
}

fn remote(
    pc: &mut RTCPeerConnection,
    peer: SocketAddr,
    sdp: RemoteSdp,
    offer: bool,
) -> Result<(Option<SocketAddr>, Vec<Format>), Error> {
    let negotiated = sdp.restrict(peer, offer)?;
    let desc = if offer {
        RTCSessionDescription::offer(negotiated.text)?
    } else {
        RTCSessionDescription::answer(negotiated.text)?
    };
    pc.set_remote_description(Instant::now(), desc)?;
    Ok((negotiated.address, negotiated.formats))
}

pub(super) async fn negotiate(
    signaling: Signaling,
    addr: SocketAddr,
    peer: SocketAddr,
) -> Result<Session, Error> {
    let mut pc = receiver()?;
    let (remote, formats, resource) = match signaling {
        Signaling::CameraStreamer(streamer) => {
            let pending = streamer.request().await?;
            let (address, formats) = remote(&mut pc, peer, pending.offer, true)?;
            let answer = local(&mut pc, addr, true)?;
            pending.reply.answer(&answer).await?;
            (address, formats, None)
        }
        Signaling::Whep(whep) => {
            let offer = local(&mut pc, addr, false)?;
            let (answer, resource) = whep.offer(&offer).await?;
            let (address, formats) = remote(&mut pc, peer, answer, false)?;
            (Some(address.ok_or(Error::Invalid)?), formats, resource)
        }
    };
    Ok(Session {
        pc,
        remote,
        formats,
        _resource: resource,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_a_camera_offer_missing_its_ice_password() {
        let addr = "127.0.0.1:9000".parse().unwrap();
        let offer = local(&mut receiver().unwrap(), addr, false)
            .unwrap()
            .replace("a=recvonly", "a=sendonly");
        let complete = RemoteSdp::parse(offer.clone()).unwrap();
        let (candidate, _) = remote(&mut receiver().unwrap(), addr, complete, true).unwrap();
        assert_eq!(candidate, Some(addr));

        let mut incomplete = sdp_types::Session::parse(offer.as_bytes()).unwrap();
        incomplete
            .attributes
            .retain(|attr| attr.attribute != "ice-pwd");
        for media in &mut incomplete.medias {
            media.attributes.retain(|attr| attr.attribute != "ice-pwd");
        }
        let mut bytes = Vec::new();
        incomplete.write(&mut bytes).unwrap();
        let parsed = RemoteSdp::parse(String::from_utf8(bytes).unwrap()).unwrap();
        assert_eq!(
            remote(&mut receiver().unwrap(), addr, parsed, true),
            Err(Error::Invalid)
        );
    }
}
