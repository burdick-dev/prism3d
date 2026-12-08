//! RTSP over TLS for retina, which speaks RTSP over plain TCP only. A relay on this host's
//! loopback takes retina's one connection and passes it through TLS to the camera.

use std::io::ErrorKind;
use std::net::Ipv4Addr;
use std::net::SocketAddr;
use std::sync::Arc;

use rustls::ClientConfig;
use rustls::pki_types::ServerName;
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
    let mut camera = match tokio::time::timeout(WAIT, TlsConnector::from(tls).connect(name, tcp))
        .await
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
        let Ok((mut reader, _)) = listener.accept().await else {
            return;
        };
        drop(listener);
        let _ = tokio::io::copy_bidirectional(&mut reader, &mut camera).await;
    });
    Ok(Relay {
        address,
        task: task.abort_handle(),
    })
}
