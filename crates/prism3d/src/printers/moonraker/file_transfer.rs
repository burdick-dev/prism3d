//! Upload only. Never use a slicer filename, follow a Location header, or
//! request that Moonraker start or queue the file.
use std::time::Duration;

use bytes::Bytes;
use reqwest::{Client, Response, StatusCode, multipart};
use serde_json::Value;
use uuid::Uuid;

use super::{request, with_key};
use crate::printers::protocol::Target;
use crate::production::Error;

pub(in crate::printers) struct FileTransfer<'a> {
    http: Client,
    target: Target<'a>,
}

impl<'a> FileTransfer<'a> {
    pub(in crate::printers) fn new(target: Target<'a>) -> Result<Self, Error> {
        // Existing LAN monitoring can use HTTP. A private toolpath may only
        // leave this host over authenticated TLS, even on a private subnet.
        let origin = url::Url::parse(target.address).map_err(|_| Error::Unsupported)?;
        let loopback = match origin.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        };
        if origin.scheme() != "https" && !(origin.scheme() == "http" && loopback) {
            return Err(Error::Unsupported);
        }
        let http = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(15))
            .build()
            .map_err(|_| Error::Unavailable)?;
        Ok(Self { http, target })
    }

    pub(in crate::printers) async fn check_idle(&self) -> Result<(), Error> {
        let url = format!(
            "{}/printer/objects/query?webhooks&print_stats&virtual_sdcard",
            self.target.address
        );
        let response = request(&self.http, &url, self.target.secret)
            .send()
            .await
            .map_err(|_| Error::Unavailable)?;
        let body = json(response, StatusCode::OK).await?;
        let status = &body["result"]["status"];
        if status["webhooks"]["state"] != "ready"
            || status["print_stats"]["state"] != "standby"
            || status["virtual_sdcard"]["is_active"] != false
        {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    pub(in crate::printers) async fn upload(
        &self,
        id: Uuid,
        bytes: Bytes,
        checksum: &str,
    ) -> Result<(), Error> {
        let filename = filename(id);
        let size = bytes.len() as u64;
        let file = multipart::Part::stream_with_length(bytes, size)
            .file_name(filename.clone())
            .mime_str("application/octet-stream")
            .map_err(|_| Error::Invalid)?;
        let form = multipart::Form::new()
            .text("root", "gcodes")
            .text("print", "false")
            .text("checksum", checksum.to_owned())
            .part("file", file);
        let url = format!("{}/server/files/upload", self.target.address);
        let response = with_key(self.http.post(url), self.target.secret)
            .multipart(form)
            .send()
            .await
            .map_err(|_| Error::Unverified)?;
        let receipt = json(response, StatusCode::CREATED).await?;
        check_receipt(&receipt, &filename, size)
    }

    /// Moonraker can run file processors after its upload checksum check.
    /// Compare the stored toolpath itself, including length, without buffering it.
    pub(in crate::printers) async fn verify(
        &self,
        id: Uuid,
        mut expected: &[u8],
    ) -> Result<(), Error> {
        let url = format!(
            "{}/server/files/gcodes/{}",
            self.target.address,
            filename(id)
        );
        let mut response = request(&self.http, &url, self.target.secret)
            .header("Cache-Control", "no-cache")
            .send()
            .await
            .map_err(|_| Error::Unverified)?;
        if response.status() != StatusCode::OK {
            return Err(Error::Unverified);
        }
        while let Some(chunk) = response.chunk().await.map_err(|_| Error::Unverified)? {
            expected = expected.strip_prefix(&chunk[..]).ok_or(Error::Unverified)?;
        }
        if !expected.is_empty() {
            return Err(Error::Unverified);
        }
        Ok(())
    }
}

fn filename(id: Uuid) -> String {
    format!("prism3d-{id}.gcode")
}

fn check_receipt(receipt: &Value, filename: &str, size: u64) -> Result<(), Error> {
    match (
        receipt["print_started"].as_bool(),
        receipt["print_queued"].as_bool(),
    ) {
        (Some(true), _) | (_, Some(true)) => return Err(Error::UnexpectedPrint),
        (Some(false), Some(false)) => {}
        _ => return Err(Error::Unverified),
    }
    if receipt["action"] != "create_file"
        || receipt["item"]["root"] != "gcodes"
        || receipt["item"]["path"] != filename
        || receipt["item"]["size"] != size
    {
        return Err(Error::Unverified);
    }
    Ok(())
}

async fn json(mut response: Response, status: StatusCode) -> Result<Value, Error> {
    if response.status() != status {
        return Err(Error::Unverified);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Error::Unverified)? {
        if body.len() + chunk.len() > 64 * 1024 {
            return Err(Error::Unverified);
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| Error::Unverified)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_transfers_require_tls_off_loopback() {
        for (address, allowed) in [
            ("https://moonraker.example:7125", true),
            ("http://127.0.0.1:7125", true),
            ("http://[::1]:7125", true),
            ("http://192.168.1.2:7125", false),
            ("http://[fd00::1]:7125", false),
            ("http://127.0.0.1.example:7125", false),
            ("ftp://127.0.0.1", false),
            ("invalid", false),
        ] {
            let target = Target {
                address,
                username: None,
                secret: None,
                serial: None,
            };
            assert_eq!(FileTransfer::new(target).is_ok(), allowed, "{address}");
        }
    }
}
