//! Just enough FTPS to read part of a file from a Bambu printer: implicit TLS on port 990, the user
//! `bblp` with the LAN access code, and passive transfers over a private data connection that
//! resumes the control connection's TLS session, which the printer insists on.

use std::sync::Arc;

use rustls::pki_types::ServerName;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio::io::BufReader;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use super::tls;

/// The printer's FTPS port.
pub const PORT: u16 = 990;

/// The longest reply line read; a printer's are a few dozen bytes.
const LINE: u64 = 1024;
/// The most lines one reply may have.
const LINES: usize = 64;

/// A signed-in FTPS connection to one printer.
pub struct Files {
    control: BufReader<TlsStream<TcpStream>>,
    host: String,
    name: ServerName<'static>,
    connector: TlsConnector,
}

impl Files {
    /// Connects to `host` on `port` and signs in as `bblp`, ready for private binary transfers.
    pub async fn open(
        host: &str,
        port: u16,
        access_code: &str,
        config: Arc<rustls::ClientConfig>,
    ) -> Option<Self> {
        let connector = TlsConnector::from(config);
        let name = ServerName::try_from(host.to_string()).ok()?;
        let tcp = TcpStream::connect((host, port)).await.ok()?;
        let control = secure(&connector, &name, tcp, "control").await?;
        let mut files = Self {
            control: BufReader::new(control),
            host: host.to_string(),
            name,
            connector,
        };
        files.expect(220).await?;
        files.ask("USER bblp", 331).await?;
        files.ask(&format!("PASS {access_code}"), 230).await?;
        files.ask("PBSZ 0", 200).await?;
        files.ask("PROT P", 200).await?;
        files.ask("TYPE I", 200).await?;
        Some(files)
    }

    /// The file's size in bytes, or `None` when there is no such file.
    pub async fn size(&mut self, path: &str) -> Option<u64> {
        let (code, text) = self.command(&format!("SIZE {path}")).await?;
        (code == 213).then(|| text.trim().parse().ok()).flatten()
    }

    /// Up to `len` bytes of the file from `offset`. A transfer is ended as soon as they are read.
    pub async fn read(&mut self, path: &str, offset: u64, len: usize) -> Option<Vec<u8>> {
        let port = self.passive().await?;
        // The printer's own address, not the one the reply names, so a transfer goes nowhere else.
        let data = TcpStream::connect((self.host.as_str(), port)).await.ok()?;
        self.ask(&format!("REST {offset}"), 350).await?;
        let (code, _) = self.command(&format!("RETR {path}")).await?;
        if !matches!(code, 125 | 150) {
            return None;
        }
        // The printer starts TLS on the data connection only once it has accepted the transfer.
        let data = secure(&self.connector, &self.name, data, "data").await?;
        let mut bytes = Vec::with_capacity(len.min(1024 * 1024));
        data.take(len as u64).read_to_end(&mut bytes).await.ok()?;
        // 226 when the whole rest of the file was read, 426 or 451 when the transfer was cut short.
        self.reply().await?;
        Some(bytes)
    }

    async fn passive(&mut self) -> Option<u16> {
        let (code, text) = self.command("PASV").await?;
        if code != 227 {
            return None;
        }
        passive_port(&text)
    }

    async fn ask(&mut self, line: &str, want: u16) -> Option<()> {
        let (code, _) = self.command(line).await?;
        (code == want).then_some(())
    }

    async fn expect(&mut self, want: u16) -> Option<()> {
        let (code, _) = self.reply().await?;
        (code == want).then_some(())
    }

    async fn command(&mut self, line: &str) -> Option<(u16, String)> {
        // A path is the only part from outside, and it must not smuggle in another command.
        if line.contains(['\r', '\n']) {
            return None;
        }
        let stream = self.control.get_mut();
        stream
            .write_all(format!("{line}\r\n").as_bytes())
            .await
            .ok()?;
        stream.flush().await.ok()?;
        self.reply().await
    }

    /// One reply: `213 1234`, or several lines from `211-Features` to `211 End`.
    async fn reply(&mut self) -> Option<(u16, String)> {
        let first = self.line().await?;
        let code: u16 = first.get(..3)?.parse().ok()?;
        if first.as_bytes().get(3) != Some(&b'-') {
            return Some((code, first.get(4..).unwrap_or_default().to_string()));
        }
        let last = format!("{code} ");
        for _ in 0..LINES {
            let line = self.line().await?;
            if let Some(text) = line.strip_prefix(&last) {
                return Some((code, text.to_string()));
            }
        }
        None
    }

    async fn line(&mut self) -> Option<String> {
        let mut line = String::new();
        (&mut self.control)
            .take(LINE)
            .read_line(&mut line)
            .await
            .ok()?;
        if !line.ends_with('\n') {
            return None;
        }
        Some(line.trim_end().to_string())
    }
}

/// File fetches are optional; log certificate failures without exposing any FTP commands.
async fn secure(
    connector: &TlsConnector,
    name: &ServerName<'static>,
    tcp: TcpStream,
    channel: &str,
) -> Option<TlsStream<TcpStream>> {
    let peer = tcp.peer_addr().ok();
    match connector.connect(name.clone(), tcp).await {
        Ok(stream) => Some(stream),
        Err(error) => {
            if tls::is_certificate_error(&error) {
                tracing::warn!(
                    ?peer,
                    channel,
                    "Bambu FTPS certificate could not be verified"
                );
            }
            None
        }
    }
}

/// The port in `Entering Passive Mode (192,168,1,20,195,149)`.
fn passive_port(text: &str) -> Option<u16> {
    let inside = text.split_once('(')?.1.split_once(')')?.0;
    let numbers: Vec<u16> = inside
        .split(',')
        .map(|part| part.trim().parse().ok())
        .collect::<Option<_>>()?;
    let [_, _, _, _, high, low] = numbers[..] else {
        return None;
    };
    if high > 255 || low > 255 {
        return None;
    }
    Some(high * 256 + low)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_passive_port_is_read_from_the_reply_and_its_address_is_ignored() {
        assert_eq!(
            passive_port("Entering Passive Mode (10,0,0,9,195,149)."),
            Some(195 * 256 + 149)
        );
        assert_eq!(passive_port("Entering Passive Mode (10,0,0,9,300,1)"), None);
        assert_eq!(passive_port("Entering Passive Mode (1,2,3)"), None);
        assert_eq!(passive_port("Entering Passive Mode"), None);
    }
}
