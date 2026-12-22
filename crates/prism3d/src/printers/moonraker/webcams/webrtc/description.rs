//! Parse the codec first, then constrain ICE candidates before negotiation.
//! No session description or reported address leaves the server.

use sdp_types::{Attribute, Fmtp, Media, RtpMap, Session};
use std::net::{IpAddr, SocketAddr};

use super::Error;

pub(super) struct RemoteSdp {
    session: Session,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Format {
    pub payload: u8,
    pub pli: bool,
}

pub(super) struct Negotiated {
    pub text: String,
    pub address: Option<SocketAddr>,
    pub formats: Vec<Format>,
}

impl RemoteSdp {
    pub(super) fn parse(text: String) -> Result<Self, Error> {
        let session = parse(&text)?;
        let video = session.medias.first().ok_or(Error::Invalid)?;
        if video.has_attribute("recvonly") || h264(video).is_empty() {
            return Err(Error::Invalid);
        }
        Ok(Self { session })
    }

    /// Only pass a single on-printer UDP host candidate to the ICE agent.
    /// Strip extra addresses (including mDNS, related addresses and relays)
    /// even when a server advertises several interfaces. The connected UDP
    /// socket independently enforces this same endpoint in both directions.
    pub(super) fn restrict(self, printer: SocketAddr, offer: bool) -> Result<Negotiated, Error> {
        let peer = printer.ip();
        let mut session = self.session;
        let video = match session.medias.as_slice() {
            [video] => video,
            [video, data] if data.media == "application" && data.proto == "UDP/DTLS/SCTP" => video,
            _ => return Err(Error::Invalid),
        };
        if !video.has_attribute("rtcp-mux") {
            return Err(Error::Invalid);
        }
        let formats = negotiate(&mut session.medias[0], offer)?;
        let selected = select_candidate(&session, printer)?;
        session.attributes.retain(not_candidate);
        for media in &mut session.medias {
            media.attributes.retain(not_candidate);
        }
        if let Some((priority, port)) = selected {
            session.medias[0].attributes.push(Attribute::with_value(
                "candidate",
                format!("1 1 udp {priority} {peer} {port} typ host"),
            ));
        }
        let mut bytes = Vec::new();
        session
            .write(&mut bytes)
            .map_err(|_write_error| Error::Invalid)?;
        Ok(Negotiated {
            text: String::from_utf8(bytes).map_err(|_not_utf8| Error::Invalid)?,
            address: selected.map(|(_, port)| SocketAddr::new(peer, port)),
            formats,
        })
    }
}

/// Answer with one supported profile. For WHEP the remote answer may
/// retain several of our payloads, and the camera can send any of those.
fn negotiate(video: &mut Media, offer: bool) -> Result<Vec<Format>, Error> {
    let mut formats: Vec<_> = h264(video)
        .into_iter()
        .filter(|&pt| compatible(video, pt))
        .filter(|pt| offer || super::peer::PROFILES.iter().any(|(id, _)| id == pt))
        .map(|payload| Format {
            payload,
            pli: supports_pli(video, payload),
        })
        .collect();
    if formats.is_empty() {
        return Err(Error::Invalid);
    }
    if offer {
        formats.truncate(1);
        let selected = formats[0].payload.to_string();
        video.fmt.clone_from(&selected);
        video.attributes.retain(|attr| keep_codec(attr, &selected));
    }
    Ok(formats)
}

fn keep_codec(attr: &Attribute, selected: &str) -> bool {
    if !matches!(attr.attribute.as_str(), "fmtp" | "rtpmap" | "rtcp-fb") {
        return true;
    }
    let pt = attr
        .value
        .as_deref()
        .and_then(|v| v.split_ascii_whitespace().next());
    pt == Some(selected) || pt == Some("*")
}

fn supports_pli(video: &Media, payload: u8) -> bool {
    let selected = format!("{payload} nack pli");
    video.attributes.iter().any(|attr| attr.attribute == "rtcp-fb"
        && matches!(attr.value.as_deref(), Some(value) if value == selected || value == "* nack pli"))
}

/// An offer can precede ICE gathering. Never mistake a list containing
/// only forbidden candidates for that case.
fn select_candidate(session: &Session, peer: SocketAddr) -> Result<Option<(u32, u16)>, Error> {
    let mut candidates = session
        .attributes
        .iter()
        .chain(session.medias.iter().flat_map(|m| &m.attributes))
        .filter(|a| a.attribute.eq_ignore_ascii_case("candidate"))
        .peekable();
    if candidates.peek().is_none() {
        return Ok(None);
    }
    candidates
        .filter_map(|a| candidate(a.value.as_deref()?, peer))
        .max()
        .map(Some)
        .ok_or(Error::Invalid)
}

fn not_candidate(attr: &Attribute) -> bool {
    !matches!(
        attr.attribute.to_ascii_lowercase().as_str(),
        "candidate" | "end-of-candidates" | "remote-candidates"
    )
}

fn candidate(text: &str, peer: SocketAddr) -> Option<(u32, u16)> {
    let mut fields = text.split_ascii_whitespace();
    fields.next()?;
    if fields.next()? != "1" || !fields.next()?.eq_ignore_ascii_case("udp") {
        return None;
    }
    let priority = fields.next()?.parse::<u32>().ok()?;
    let host = fields.next()?.parse::<IpAddr>().ok()?;
    let port = fields.next()?.parse::<u16>().ok()?;
    if !super::permits(peer, SocketAddr::new(host, port))
        || fields.next()? != "typ"
        || fields.next()? != "host"
    {
        return None;
    }
    Some((priority, port))
}

fn compatible(video: &Media, payload: u8) -> bool {
    let mut formats = video
        .attributes_typed::<Fmtp>()
        .flatten()
        .filter(|f| f.fmt == payload);
    let Some(format) = formats.next() else {
        return false;
    };
    if formats.next().is_some() {
        return false;
    }
    let parameter = |key: &str| {
        format
            .format_specific_params
            .iter()
            .find(|p| p.param.eq_ignore_ascii_case(key))
            .and_then(|p| p.val.as_deref())
    };
    let profile = parameter("profile-level-id").unwrap_or("42e01f");
    parameter("packetization-mode") == Some("1")
        && profile.len() == 6
        && profile.bytes().all(|b| b.is_ascii_hexdigit())
        && matches!(&profile[..2], "42" | "4d" | "4D" | "64")
}

/// Only send a bounded, receive-only video description from the local peer.
pub(super) fn local(text: &str, limit: usize) -> Result<(), Error> {
    if text.len() > limit {
        return Err(Error::Invalid);
    }
    let session = parse(text)?;
    if session
        .medias
        .iter()
        .any(|media| media.has_attribute("recvonly") && !h264(media).is_empty())
    {
        Ok(())
    } else {
        Err(Error::Invalid)
    }
}

fn parse(text: &str) -> Result<Session, Error> {
    if text.contains('\0') || !text.starts_with("v=0\r\n") || text.lines().count() > 512 {
        return Err(Error::Invalid);
    }
    let session = Session::parse(text.as_bytes()).map_err(|_parse_error| Error::Invalid)?;
    if session.origin.sess_id.is_empty() || session.times.is_empty() {
        return Err(Error::Invalid);
    }
    Ok(session)
}

fn h264(media: &Media) -> Vec<u8> {
    if media.media != "video"
        || media.proto != "UDP/TLS/RTP/SAVPF"
        || media.port == 0
        || media.has_attribute("inactive")
    {
        return Vec::new();
    }
    let mut supported = [false; 128];
    let mut seen = [false; 128];
    for map in media.attributes_typed::<RtpMap>().flatten() {
        let id = usize::from(map.payload_type);
        supported[id] =
            !seen[id] && map.encoding_name.eq_ignore_ascii_case("H264") && map.clock_rate == 90_000;
        seen[id] = true;
    }
    media
        .fmt
        .split_ascii_whitespace()
        .filter_map(|pt| pt.parse::<u8>().ok())
        .filter(|&pt| supported.get(usize::from(pt)) == Some(&true))
        .take(16)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIDEO: &str = concat!(
        "v=0\r\no=- 42 1 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\n",
        "m=video 9 UDP/TLS/RTP/SAVPF 102\r\nc=IN IP4 0.0.0.0\r\n",
        "a=rtcp-mux\r\na=sendonly\r\na=rtpmap:102 H264/90000\r\n",
        "a=fmtp:102 packetization-mode=1;profile-level-id=42e01f\r\n"
    );
    const HOST: &str = "a=candidate:2 1 UDP 100 192.168.1.7 9000 typ host generation 0\r\n";

    fn restrict(text: String) -> Result<(String, Option<SocketAddr>), Error> {
        let negotiated =
            RemoteSdp::parse(text)?.restrict("192.168.1.7:80".parse().unwrap(), true)?;
        Ok((negotiated.text, negotiated.address))
    }

    /// The video of a description this module wrote.
    fn video(sdp: &str) -> Media {
        Session::parse(sdp.as_bytes()).unwrap().medias.remove(0)
    }

    /// The value of each of a media's attributes called `name`.
    fn values<'a>(media: &'a Media, name: &str) -> Vec<&'a str> {
        media
            .attributes
            .iter()
            .filter(|attribute| attribute.attribute == name)
            .filter_map(|attribute| attribute.value.as_deref())
            .collect()
    }

    #[test]
    fn loopback_must_use_the_configured_port_for_ice() {
        let printer = "127.0.0.1:9000".parse().unwrap();
        let candidate = HOST.replace("192.168.1.7", "127.0.0.1");
        let text = format!("{VIDEO}{candidate}");
        assert_eq!(
            RemoteSdp::parse(text.clone())
                .unwrap()
                .restrict(printer, true)
                .unwrap()
                .address,
            Some(printer)
        );
        assert!(
            RemoteSdp::parse(text.replace(" 9000 ", " 9001 "))
                .unwrap()
                .restrict(printer, true)
                .is_err()
        );
    }

    #[test]
    fn negotiate_only_supported_formats_not_the_first_mapping() {
        let mut text = VIDEO.replace("SAVPF 102", "SAVPF 97 102 104");
        text.push_str("a=rtpmap:97 H264/90000\r\na=fmtp:97 packetization-mode=0\r\n");
        text.push_str("a=rtpmap:104 H264/90000\r\na=fmtp:104 packetization-mode=1;profile-level-id=42001f\r\na=rtcp-fb:104 nack pli\r\n");
        let (offer, _) = restrict(text.clone()).unwrap();
        let video = video(&offer);
        assert_eq!(video.fmt, "102");
        assert_eq!(values(&video, "rtpmap"), ["102 H264/90000"]);
        assert_eq!(
            values(&video, "fmtp"),
            ["102 packetization-mode=1;profile-level-id=42e01f"]
        );
        assert_eq!(values(&video, "rtcp-fb"), [""; 0]);
        let answer = RemoteSdp::parse(text)
            .unwrap()
            .restrict("192.168.1.7:80".parse().unwrap(), false)
            .unwrap();
        assert_eq!(
            answer.formats,
            [
                Format {
                    payload: 102,
                    pli: false
                },
                Format {
                    payload: 104,
                    pli: true
                }
            ]
        );
    }

    #[test]
    fn only_an_active_listed_h264_video_payload_qualifies() {
        for bad in [
            VIDEO.replace("90000", "48000"),
            VIDEO.replace("video 9", "video 0"),
            VIDEO.replace("sendonly", "inactive"),
            VIDEO.replace("rtpmap:102", "rtpmap:97"),
            VIDEO.replace("UDP/TLS/RTP/SAVPF", "RTP/AVP"),
            VIDEO.replace("video", "audio"),
            VIDEO.replace("t=0 0\r\n", ""),
            VIDEO.replace("t=0 0", "t=invalid"),
        ] {
            assert!(RemoteSdp::parse(bad).is_err());
        }
    }

    #[test]
    fn only_one_udp_candidate_for_the_pinned_peer_survives() {
        for bad in [
            HOST.replace("192.168.1.7", "127.0.0.1"),
            HOST.replace("192.168.1.7", "printer.local"),
            HOST.replace("192.168.1.7", "169.254.169.254"),
            HOST.replace("9000", "53"),
            HOST.replace("UDP", "tcp"),
            HOST.replace("1 UDP", "2 UDP"),
            HOST.replace("typ host", "typ srflx raddr 192.168.1.7 rport 9000"),
            HOST.replace("typ host", "typ relay"),
        ] {
            assert!(restrict(format!("{VIDEO}{bad}")).is_err());
            let (sdp, remote) = restrict(format!("{VIDEO}{bad}{HOST}")).unwrap();
            assert_eq!(remote, Some("192.168.1.7:9000".parse().unwrap()));
            assert_eq!(
                values(&video(&sdp), "candidate"),
                ["1 1 udp 100 192.168.1.7 9000 typ host"]
            );
        }
    }

    #[test]
    fn reject_extra_tracks_and_incompatible_h264_before_ice() {
        for bad in [
            VIDEO.replace("a=rtcp-mux\r\n", ""),
            VIDEO.replace("mode=1", "mode=2"),
            VIDEO.replace("42e01f", "f4001f"),
            VIDEO.replace("42e01f", "42☃0"),
            VIDEO.replace("fmtp:102", "fmtp:103"),
            format!("{VIDEO}a=fmtp:102 packetization-mode=1\r\n"),
            format!("{VIDEO}m=video 9 UDP/TLS/RTP/SAVPF 102\r\n"),
            format!("{VIDEO}{}", "a=sendonly\r\n".repeat(512)),
        ] {
            assert!(restrict(format!("{bad}{HOST}")).is_err());
        }
        let with_data = format!(
            "{VIDEO}{HOST}m=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\na=sctp-port:5000\r\n{HOST}"
        );
        assert_eq!(
            restrict(with_data)
                .unwrap()
                .0
                .matches("a=candidate:")
                .count(),
            1
        );
    }
}
