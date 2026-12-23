//! The same H.264 clip and RTSP wire format for workshop and private cameras.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

const CLIP: &[u8] = include_bytes!("../../../../apps/printers/service/tests/fixtures/camera.h264");

/// The clip's NAL units, grouped into frames: each frame ends at its slice.
pub fn frames() -> Vec<Vec<Vec<u8>>> {
    let mut starts = Vec::new();
    for at in 0..CLIP.len() - 3 {
        if CLIP[at..at + 3] == [0, 0, 1] {
            starts.push(at + 3);
        }
    }
    let mut frames = vec![Vec::new()];
    for (index, &start) in starts.iter().enumerate() {
        let end = starts.get(index + 1).map_or(CLIP.len(), |next| next - 3);
        let mut nal = CLIP[start..end].to_vec();
        while nal.last() == Some(&0) {
            nal.pop();
        }
        let slice = matches!(nal[0] & 0x1F, 1 | 5);
        frames.last_mut().unwrap().push(nal);
        if slice {
            frames.push(Vec::new());
        }
    }
    frames.pop();
    frames
}

pub fn reply(cseq: &str, status: &str, headers: &[String], body: &str) -> Vec<u8> {
    let mut text = format!("RTSP/1.0 {status}\r\nCSeq: {cseq}\r\n");
    for header in headers {
        text.push_str(header);
        text.push_str("\r\n");
    }
    text.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    text.into_bytes()
}

pub fn sdp(frames: &[Vec<Vec<u8>>]) -> String {
    let sps = &frames[0][0];
    let pps = &frames[0][1];
    let profile: String = sps[1..4].iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "v=0\r\no=- 0 0 IN IP4 127.0.0.1\r\ns=Prism3D test camera\r\nt=0 0\r\n\
         m=video 0 RTP/AVP 96\r\na=rtpmap:96 H264/90000\r\n\
         a=fmtp:96 packetization-mode=1;profile-level-id={profile};sprop-parameter-sets={},{}\r\n\
         a=control:trackID=0\r\n",
        STANDARD.encode(sps),
        STANDARD.encode(pps)
    )
}

/// One frame as interleaved RTP packets on channel 0, a NAL unit each, marked at the end.
pub fn packets(frame: &[Vec<u8>], sequence: &mut u16, timestamp: u32) -> Vec<u8> {
    let mut out = Vec::new();
    for (index, nal) in frame.iter().enumerate() {
        let marker = if index + 1 == frame.len() { 0x80 } else { 0 };
        let mut packet = vec![0x80, marker | 96];
        packet.extend_from_slice(&sequence.to_be_bytes());
        packet.extend_from_slice(&timestamp.to_be_bytes());
        packet.extend_from_slice(&0x5052_4933u32.to_be_bytes());
        packet.extend_from_slice(nal);
        *sequence = sequence.wrapping_add(1);
        out.extend_from_slice(&[b'$', 0]);
        out.extend_from_slice(&u16::try_from(packet.len()).unwrap().to_be_bytes());
        out.extend_from_slice(&packet);
    }
    out
}
