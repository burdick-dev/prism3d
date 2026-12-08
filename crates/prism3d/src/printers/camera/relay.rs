//! RTSP over TLS for retina, which speaks RTSP over plain TCP only. A relay on this host's
//! loopback takes retina's one connection and passes it through TLS to the camera.
//!
//! A camera serving RTSPS may turn away a request whose address says `rtsp://`, as a Bambu
//! printer's LIVE555 server does with a redirect, so the relay says `rtsps://` in each request
//! line it passes on. Digest sign-in still holds: the server checks the signature against the
//! address in the `Authorization` header, which retina signed and the relay leaves alone.

use std::io;
use std::io::ErrorKind;
use std::net::Ipv4Addr;
use std::net::SocketAddr;
use std::sync::Arc;

use rustls::ClientConfig;
use rustls::pki_types::ServerName;
use tokio::io::AsyncBufRead;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWrite;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::task::AbortHandle;
use tokio_rustls::TlsConnector;

use super::WAIT;
use super::failure::Failure;
use super::failure::Problem;

/// A relay to one camera. Dropping it closes both connections.
pub(super) struct Relay {
    pub address: SocketAddr,
    task: AbortHandle,
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Connects to the camera at `host`:`port` over TLS and opens a relay to it. A camera that refuses
/// the connection fails as `refused`, because for a Bambu printer that means LAN Mode Liveview is
/// off.
pub(super) async fn open(
    host: &str,
    port: u16,
    tls: Arc<ClientConfig>,
    refused: Failure,
) -> Result<Relay, Problem> {
    let tcp = match tokio::time::timeout(WAIT, TcpStream::connect((host, port))).await {
        Ok(Ok(tcp)) => tcp,
        Ok(Err(error)) if error.kind() == ErrorKind::ConnectionRefused => {
            return Err(Problem::new(refused, format!("connect: {error}")));
        }
        Ok(Err(error)) => {
            return Err(Problem::new(
                Failure::Unreachable,
                format!("connect: {error}"),
            ));
        }
        Err(_) => {
            return Err(Problem::new(
                Failure::Unreachable,
                format!("connect: no answer in {WAIT:?}"),
            ));
        }
    };
    let name = ServerName::try_from(host.to_string())
        .map_err(|error| Problem::new(Failure::Unreachable, format!("TLS name: {error}")))?;
    let camera = match tokio::time::timeout(WAIT, TlsConnector::from(tls).connect(name, tcp)).await
    {
        Ok(Ok(camera)) => camera,
        Ok(Err(error)) => return Err(Problem::new(Failure::Unreachable, format!("TLS: {error}"))),
        Err(_) => {
            return Err(Problem::new(
                Failure::Unreachable,
                format!("TLS: no answer in {WAIT:?}"),
            ));
        }
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .map_err(|error| Problem::new(Failure::Unreachable, format!("relay: {error}")))?;
    let address = listener
        .local_addr()
        .map_err(|error| Problem::new(Failure::Unreachable, format!("relay: {error}")))?;
    let task = tokio::spawn(async move {
        let Ok((local, _)) = listener.accept().await else {
            return;
        };
        drop(listener);
        let (from_retina, mut to_retina) = local.into_split();
        let (mut from_camera, to_camera) = tokio::io::split(camera);
        tokio::select! {
            _ = requests(BufReader::new(from_retina), to_camera) => {}
            _ = tokio::io::copy(&mut from_camera, &mut to_retina) => {}
        }
    });
    Ok(Relay {
        address,
        task: task.abort_handle(),
    })
}

/// Passes retina's requests and interleaved data on to the camera, each request line saying
/// `rtsps://`.
async fn requests(
    mut from: impl AsyncBufRead + Unpin,
    mut to: impl AsyncWrite + Unpin,
) -> io::Result<()> {
    loop {
        let waiting = from.fill_buf().await?;
        if waiting.is_empty() {
            return Ok(());
        }
        let message = if waiting[0] == b'$' {
            interleaved(&mut from).await?
        } else {
            request(&mut from).await?
        };
        to.write_all(&message).await?;
        to.flush().await?;
    }
}

/// One interleaved packet: `$`, the channel, its length, and its data.
async fn interleaved(from: &mut (impl AsyncBufRead + Unpin)) -> io::Result<Vec<u8>> {
    let mut packet = vec![0; 4];
    from.read_exact(&mut packet).await?;
    let length = usize::from(u16::from_be_bytes([packet[2], packet[3]]));
    packet.resize(4 + length, 0);
    from.read_exact(&mut packet[4..]).await?;
    Ok(packet)
}

/// One request, its first line made secure, with its body.
async fn request(from: &mut (impl AsyncBufRead + Unpin)) -> io::Result<Vec<u8>> {
    let mut message = Vec::new();
    let mut body = 0;
    loop {
        let mut line = Vec::new();
        if from.read_until(b'\n', &mut line).await? == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        if message.is_empty() {
            line = secure(&line);
        } else if let Some(length) = content_length(&line) {
            body = length;
        }
        let ended = line.trim_ascii().is_empty();
        message.extend_from_slice(&line);
        if ended {
            break;
        }
    }
    let start = message.len();
    message.resize(start + body, 0);
    from.read_exact(&mut message[start..]).await?;
    Ok(message)
}

/// A request line whose address says `rtsps://` where it said `rtsp://`.
fn secure(line: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(line);
    match text.split_once(" rtsp://") {
        Some((method, rest)) if !method.contains(' ') => {
            format!("{method} rtsps://{rest}").into_bytes()
        }
        _ => line.to_vec(),
    }
}

fn content_length(line: &[u8]) -> Option<usize> {
    let text = std::str::from_utf8(line).ok()?;
    let (name, value) = text.split_once(':')?;
    name.trim()
        .eq_ignore_ascii_case("content-length")
        .then(|| value.trim().parse().ok())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_line_says_rtsps() {
        let line = b"DESCRIBE rtsp://127.0.0.1:40000/streaming/live/1 RTSP/1.0\r\n";
        assert_eq!(
            secure(line),
            b"DESCRIBE rtsps://127.0.0.1:40000/streaming/live/1 RTSP/1.0\r\n"
        );
    }

    #[test]
    fn a_line_already_secure_or_not_a_request_is_left_alone() {
        let secure_already = b"SETUP rtsps://printer/streaming/live/1/track1 RTSP/1.0\r\n";
        assert_eq!(secure(secure_already), secure_already);
        let header = b"Authorization: Digest uri=\"rtsp://127.0.0.1:40000/1\"\r\n";
        assert_eq!(secure(header), header);
    }

    #[tokio::test]
    async fn requests_and_interleaved_data_pass_on_whole() {
        let mut sent =
            b"SET_PARAMETER rtsp://camera/1 RTSP/1.0\r\nContent-Length: 5\r\n\r\nhello".to_vec();
        sent.extend_from_slice(&[b'$', 1, 0, 3, 7, 8, 9]);
        sent.extend_from_slice(b"GET_PARAMETER rtsp://camera/1 RTSP/1.0\r\nCSeq: 4\r\n\r\n");
        let mut passed = Vec::new();
        requests(&sent[..], &mut passed).await.unwrap();
        let mut expected =
            b"SET_PARAMETER rtsps://camera/1 RTSP/1.0\r\nContent-Length: 5\r\n\r\nhello".to_vec();
        expected.extend_from_slice(&[b'$', 1, 0, 3, 7, 8, 9]);
        expected.extend_from_slice(b"GET_PARAMETER rtsps://camera/1 RTSP/1.0\r\nCSeq: 4\r\n\r\n");
        assert_eq!(passed, expected);
    }
}
