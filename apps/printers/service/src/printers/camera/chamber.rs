//! A Bambu A1 or P1's camera: JPEG frames over TLS on port 6000, while LAN Mode Liveview is on.
//! Prism3D signs in with an 80-byte packet: the length of what follows (0x40) and the command
//! (0x3000) as little-endian 32-bit numbers, eight zero bytes, then `bblp` and the access code,
//! each padded with zeros to 32 bytes. Each frame then comes as a 16-byte header, whose first
//! little-endian 32-bit number is the JPEG's length, and the JPEG.
//!
//! The frames are passed on as MJPEG, like an MJPEG camera's.

use std::io;
use std::sync::Arc;

use bytes::Bytes;
use rustls::ClientConfig;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWrite;
use tokio::io::AsyncWriteExt;
use url::Url;

use super::WAIT;
use super::bambu;
use super::failure::Failure;
use super::failure::Problem;
use super::pieces::Feed;
use super::pieces::Keep;
use super::pieces::Piece;
use super::relay;
use super::still::Still;

/// The largest frame Prism3D accepts.
const LARGEST_FRAME: usize = 8 * 1024 * 1024;

/// Reads the camera at `url` into `feed` until it fails, and says why.
pub(super) async fn read(
    url: &Url,
    feed: &Feed,
    tls: Arc<ClientConfig>,
    access_code: &str,
) -> Failure {
    match stream(url, feed, tls, access_code).await {
        Ok(()) => Failure::Unreachable,
        Err(problem) => problem.logged(url),
    }
}

async fn stream(
    url: &Url,
    feed: &Feed,
    tls: Arc<ClientConfig>,
    access_code: &str,
) -> Result<(), Problem> {
    let host = url.host_str().unwrap_or_default();
    let port = url.port().unwrap_or(bambu::CHAMBER_PORT);
    let mut camera = relay::connect(host, port, tls, feed).await?;
    sign_in_to(&mut camera, access_code).await?;
    loop {
        let started = tokio::time::Instant::now();
        let frame = match tokio::time::timeout(WAIT, next_frame(&mut camera)).await {
            Ok(Ok(frame)) => frame,
            Ok(Err(error)) => {
                return Err(Problem::new(
                    Failure::Unreachable,
                    format!("frame: {error}"),
                ));
            }
            Err(_) => {
                let detail = format!("no frame in {WAIT:?}");
                return Err(Problem::new(Failure::Unreachable, detail));
            }
        };
        feed.keep_since(started, Still::Jpeg(frame.clone()));
        feed.send(
            Piece::Frame {
                bytes: frame,
                key: true,
            },
            Keep::After(0),
        );
    }
}

/// Send the sign-in and flush it, since TLS can hold the last bytes back until flushed.
async fn sign_in_to(
    camera: &mut (impl AsyncWrite + Unpin),
    access_code: &str,
) -> Result<(), Problem> {
    let sending = async {
        camera.write_all(&sign_in(access_code)).await?;
        camera.flush().await
    };
    match tokio::time::timeout(WAIT, sending).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(Problem::new(
            Failure::Unreachable,
            format!("sign-in: {error}"),
        )),
        Err(_) => Err(Problem::new(
            Failure::Unreachable,
            format!("sign-in took over {WAIT:?}"),
        )),
    }
}

/// The packet that signs in as `bblp` with `access_code`. A code longer than 32 bytes is cut
/// short; Bambu's are eight characters.
fn sign_in(access_code: &str) -> [u8; 80] {
    let mut packet = [0; 80];
    packet[0..4].copy_from_slice(&0x40u32.to_le_bytes());
    packet[4..8].copy_from_slice(&0x3000u32.to_le_bytes());
    packet[16..20].copy_from_slice(b"bblp");
    let code = access_code.as_bytes();
    let length = code.len().min(32);
    packet[48..48 + length].copy_from_slice(&code[..length]);
    packet
}

/// The next frame's JPEG.
async fn next_frame(camera: &mut (impl AsyncRead + Unpin)) -> io::Result<Bytes> {
    let mut header = [0; 16];
    camera.read_exact(&mut header).await?;
    let length = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let length = usize::try_from(length).unwrap_or(usize::MAX);
    if length == 0 || length > LARGEST_FRAME {
        let message = format!("a frame of {length} bytes");
        return Err(io::Error::new(io::ErrorKind::InvalidData, message));
    }
    let mut jpeg = vec![0; length];
    camera.read_exact(&mut jpeg).await?;
    if !jpeg.starts_with(&[0xFF, 0xD8]) {
        let message = "a frame that is not a JPEG";
        return Err(io::Error::new(io::ErrorKind::InvalidData, message));
    }
    Ok(jpeg.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn framed(jpeg: &[u8]) -> Vec<u8> {
        let mut frame = u32::try_from(jpeg.len()).unwrap().to_le_bytes().to_vec();
        frame.extend_from_slice(&[0; 12]);
        frame.extend_from_slice(jpeg);
        frame
    }

    #[test]
    fn the_sign_in_packet_names_bblp_and_the_access_code() {
        let packet = sign_in("1234abcd");
        assert_eq!(&packet[0..8], &[0x40, 0, 0, 0, 0, 0x30, 0, 0]);
        assert_eq!(&packet[8..16], &[0; 8]);
        assert_eq!(&packet[16..20], b"bblp");
        assert_eq!(&packet[20..48], &[0; 28]);
        assert_eq!(&packet[48..56], b"1234abcd");
        assert_eq!(&packet[56..80], &[0; 24]);
    }

    #[test]
    fn a_code_too_long_for_the_packet_is_cut_short() {
        let packet = sign_in(&"x".repeat(40));
        assert_eq!(&packet[48..80], "x".repeat(32).as_bytes());
    }

    #[tokio::test(start_paused = true)]
    async fn the_sign_in_reaches_a_camera_behind_a_buffer_that_holds_it_back() {
        let (near, mut far) = tokio::io::duplex(1024);
        let mut held = tokio::io::BufWriter::new(near);
        sign_in_to(&mut held, "1234abcd").await.unwrap();
        let mut received = [0; 80];
        tokio::time::timeout(WAIT, far.read_exact(&mut received))
            .await
            .expect("the sign-in was never flushed")
            .unwrap();
        assert_eq!(received, sign_in("1234abcd"));
    }

    #[tokio::test]
    async fn frames_are_read_one_after_another() {
        let mut sent = framed(b"\xFF\xD8one\xFF\xD9");
        sent.extend(framed(b"\xFF\xD8two\xFF\xD9"));
        let mut camera = &sent[..];
        assert_eq!(
            &next_frame(&mut camera).await.unwrap()[..],
            b"\xFF\xD8one\xFF\xD9"
        );
        assert_eq!(
            &next_frame(&mut camera).await.unwrap()[..],
            b"\xFF\xD8two\xFF\xD9"
        );
    }

    #[tokio::test]
    async fn an_empty_or_unreadable_frame_is_refused() {
        let empty = framed(b"");
        assert!(next_frame(&mut &empty[..]).await.is_err());
        let text = framed(b"not a picture");
        assert!(next_frame(&mut &text[..]).await.is_err());
        let mut huge = u32::MAX.to_le_bytes().to_vec();
        huge.extend_from_slice(&[0; 12]);
        assert!(next_frame(&mut &huge[..]).await.is_err());
    }
}
