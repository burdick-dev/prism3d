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
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWrite;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpListener;
use tokio::net::TcpStream;
use tokio::task::AbortHandle;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use super::failure::Failure;
use super::failure::Problem;
use super::{Feed, WAIT};
use crate::printers::bambu::tls::is_certificate_error;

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

/// Connect to the Bambu camera over TLS and open a relay to it.
pub(super) async fn open(
    host: &str,
    port: u16,
    tls: Arc<ClientConfig>,
    feed: &Feed,
) -> Result<Relay, Problem> {
    let camera = connect(host, port, tls, feed).await?;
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
        pass(local, camera).await;
    });
    Ok(Relay {
        address,
        task: task.abort_handle(),
    })
}

/// Observe the actual camera socket rather than opening a second one just for diagnostics.
pub(super) async fn connect(
    host: &str,
    port: u16,
    tls: Arc<ClientConfig>,
    feed: &Feed,
) -> Result<TlsStream<TcpStream>, Problem> {
    let tcp = match tokio::time::timeout(WAIT, TcpStream::connect((host, port))).await {
        Ok(Ok(tcp)) => tcp,
        Ok(Err(error)) if error.kind() == ErrorKind::ConnectionRefused => {
            return Err(Problem::new(Failure::Liveview, format!("connect: {error}")));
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
    feed.port_opened();
    let name = ServerName::try_from(host.to_string())
        .map_err(|error| Problem::new(Failure::Unreachable, format!("TLS name: {error}")))?;
    let camera = match tokio::time::timeout(WAIT, TlsConnector::from(tls).connect(name, tcp)).await
    {
        Ok(Ok(camera)) => camera,
        Ok(Err(error)) if is_certificate_error(&error) => {
            return Err(Problem::new(Failure::Certificate, format!("TLS: {error}")));
        }
        Ok(Err(error)) => return Err(Problem::new(Failure::Unreachable, format!("TLS: {error}"))),
        Err(_) => {
            return Err(Problem::new(
                Failure::Unreachable,
                format!("TLS: no answer in {WAIT:?}"),
            ));
        }
    };
    Ok(camera)
}

/// Passes one session between retina and the camera until the camera closes. Once retina stops
/// sending, the camera is told so, and its replies still reach retina, as a TEARDOWN's does.
async fn pass(
    retina: impl AsyncRead + AsyncWrite + Send,
    camera: impl AsyncRead + AsyncWrite + Send,
) {
    let (from_retina, mut to_retina) = tokio::io::split(retina);
    let (mut from_camera, mut to_camera) = tokio::io::split(camera);
    let sending = async {
        let _ = requests(BufReader::new(from_retina), &mut to_camera).await;
        let _ = to_camera.shutdown().await;
        // The camera's side decides when the session ends.
        std::future::pending::<()>().await;
    };
    tokio::select! {
        () = sending => {}
        _ = tokio::io::copy(&mut from_camera, &mut to_retina) => {}
    }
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

    /// Waits for `reading`, which fails the test if it is still waiting once everything else is.
    async fn finished<T>(reading: impl std::future::Future<Output = T>) -> T {
        let limit = std::time::Duration::from_secs(5);
        tokio::time::timeout(limit, reading)
            .await
            .expect("still waiting")
    }

    #[tokio::test]
    async fn an_invalid_host_is_not_a_liveview_refusal() {
        let feed = Feed::new();
        let tls = crate::BambuTrust::default().config("test-printer");
        // An embedded NUL fails address conversion locally, before DNS or TCP.
        let problem = connect("bad\0host", 322, tls, &feed).await.unwrap_err();
        assert_eq!(problem.failure, Failure::Unreachable);
        assert!(problem.detail.starts_with("connect:"));
        assert!(!feed.port_open());
    }

    #[tokio::test]
    async fn a_silent_or_disconnected_tls_peer_still_counts_as_an_open_port() {
        check_tls_interruption(false).await;
        check_tls_interruption(true).await;
    }

    async fn check_tls_interruption(stall: bool) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let feed = Arc::new(Feed::new());
        let reading = feed.clone();
        let tls = crate::BambuTrust::default().config("test-printer");
        let attempt =
            tokio::spawn(
                async move { connect("127.0.0.1", port, tls, &reading).await.unwrap_err() },
            );
        let (mut stream, _) = finished(listener.accept()).await.unwrap();
        // Wait for the TLS client hello, not just the TCP accept.
        assert_ne!(finished(stream.read(&mut [0; 4096])).await.unwrap(), 0);
        if stall {
            tokio::time::pause();
        } else {
            drop(stream);
        }
        let problem = tokio::time::timeout(WAIT * 2, attempt)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(problem.failure, Failure::Unreachable);
        assert!(feed.port_open());
        assert!(problem.detail.starts_with("TLS:"));
        assert_eq!(problem.detail.contains("no answer"), stall);
    }

    // The clock is paused, so a read that would wait forever fails at once.
    #[tokio::test(start_paused = true)]
    async fn a_reply_after_retina_stops_sending_still_reaches_it() {
        let (mut retina, relay_retina) = tokio::io::duplex(1024);
        let (relay_camera, mut camera) = tokio::io::duplex(1024);
        tokio::spawn(pass(relay_retina, relay_camera));
        let teardown = b"TEARDOWN rtsp://camera/1 RTSP/1.0\r\nCSeq: 5\r\n\r\n";
        retina.write_all(teardown).await.unwrap();
        retina.shutdown().await.unwrap();
        let mut received = Vec::new();
        finished(camera.read_to_end(&mut received)).await.unwrap();
        assert_eq!(received, secure(teardown));
        let reply = b"RTSP/1.0 200 OK\r\nCSeq: 5\r\n\r\n";
        camera.write_all(reply).await.unwrap();
        drop(camera);
        let mut replied = Vec::new();
        finished(retina.read_to_end(&mut replied)).await.unwrap();
        assert_eq!(replied, reply);
    }

    #[tokio::test]
    async fn a_truncated_request_does_not_forward_partial_headers_or_body() {
        let complete = b"OPTIONS * RTSP/1.0\r\nCSeq: 1\r\n\r\n";
        for partial in [
            &b"DESCRIBE rtsp://camera/1 RTSP/1.0\r\nCSeq: 2\r\n"[..],
            b"SET_PARAMETER rtsp://camera/1 RTSP/1.0\r\nContent-Length: 5\r\n\r\nhi",
            b"$\x01\x00\x03\x07",
        ] {
            let sent = [complete.as_slice(), partial].concat();
            let mut passed = Vec::new();
            let error = requests(&sent[..], &mut passed).await.unwrap_err();
            assert_eq!(error.kind(), ErrorKind::UnexpectedEof);
            assert_eq!(passed, complete);
        }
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
