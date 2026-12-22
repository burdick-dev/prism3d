//! Staging never requests a start. Only a separate authorized dispatch may
//! start the exact server-named file. Never follow redirects or retry writes.
#[cfg(unix)]
mod dispatch;

use std::time::Duration;

use bytes::Bytes;
use reqwest::{Client, Response, StatusCode, multipart};
use serde_json::Value;
use uuid::Uuid;

use super::{details, request, u1_metadata, with_key};
use crate::printers::protocol::Target;
use crate::production::Error;
use crate::production::u1::{Blocker, Slice, Span};

const SMALL_RESPONSE: usize = 64 * 1024;
const U1_SETTINGS_RESPONSE: usize = 1024 * 1024;
const EXTRUDERS: [&str; 4] = ["extruder", "extruder1", "extruder2", "extruder3"];

pub(in crate::printers) struct FileTransfer<'a> {
    http: Client,
    target: Target<'a>,
}

impl<'a> FileTransfer<'a> {
    pub(in crate::printers) fn new(target: Target<'a>) -> Result<Self, Error> {
        // Existing LAN monitoring can use HTTP. A private toolpath may only
        // leave this host over authenticated TLS, even on a private subnet.
        let origin = url::Url::parse(target.address).map_err(|_invalid| Error::Unsupported)?;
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
            .map_err(|_build_error| Error::Unavailable)?;
        Ok(Self { http, target })
    }

    pub(in crate::printers) async fn check_idle(&self, slice: Option<&Slice>) -> Result<(), Error> {
        let mut url = format!(
            "{}/printer/objects/query?webhooks&print_stats&virtual_sdcard",
            self.target.address
        );
        if slice.is_some() {
            // Monitoring can use a stale product cache and fallback sizes.
            // For staging require a fresh U1 report and live per-head data.
            u1_metadata::product(self.target.address, self.target.secret)
                .await
                .and_then(|product| product.firmware)
                .ok_or(Blocker::Machine)?;
            url.push_str(
                "&print_task_config=extruder_map_table,filament_type,filament_exist\
                          &extruder=nozzle_diameter&extruder1=nozzle_diameter\
                          &extruder2=nozzle_diameter&extruder3=nozzle_diameter\
                          &toolhead=axis_minimum,axis_maximum&configfile=settings",
            );
        }
        let response = request(&self.http, &url, self.target.secret)
            .header("Cache-Control", "no-cache")
            .send()
            .await
            .map_err(|_transport| Error::Unavailable)?;
        // Klipper settings include the entire configuration, not just heaters.
        // They never leave this probe or change the upload receipt budget.
        let limit = if slice.is_some() {
            U1_SETTINGS_RESPONSE
        } else {
            SMALL_RESPONSE
        };
        let body = json(response, StatusCode::OK, limit).await?;
        let status = &body["result"]["status"];
        if status["webhooks"]["state"] != "ready"
            || status["print_stats"]["state"] != "standby"
            || status["virtual_sdcard"]["is_active"] != false
        {
            return Err(Error::Conflict);
        }
        if let Some(slice) = slice {
            check_u1(status, slice)?;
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
            .map_err(|_invalid_mime| Error::Invalid)?;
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
            .map_err(|_transport| Error::Unverified)?;
        let receipt = json(response, StatusCode::CREATED, SMALL_RESPONSE).await?;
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
            .map_err(|_transport| Error::Unverified)?;
        if response.status() != StatusCode::OK {
            return Err(Error::Unverified);
        }
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_transport| Error::Unverified)?
        {
            expected = expected.strip_prefix(&chunk[..]).ok_or(Error::Unverified)?;
        }
        if !expected.is_empty() {
            return Err(Error::Unverified);
        }
        Ok(())
    }
}

fn check_u1(status: &Value, slice: &Slice) -> Result<(), Blocker> {
    let feeds = &status["print_task_config"];
    // U1 has 32 logical extruders and four physical feeds. Never substitute
    // a different head just because the material on it happens to match.
    let mapping = feeds["extruder_map_table"]
        .as_array()
        .ok_or(Blocker::Mapping)?;
    if mapping.len() != 32 || mapping[slice.tool].as_u64() != Some(slice.tool as u64) {
        return Err(Blocker::Mapping);
    }
    let name = EXTRUDERS[slice.tool];
    let diameter = u1_metadata::diameter(&status[name]["nozzle_diameter"]);
    if diameter != Some(f64::from(slice.nozzle_microns.get()) / 1000.0) {
        return Err(Blocker::Nozzle);
    }
    let loaded = feeds["filament_exist"].as_array().filter(|v| v.len() == 4);
    let kinds = feeds["filament_type"].as_array().filter(|v| v.len() == 4);
    if !loaded.is_some_and(|v| v[slice.tool] == true)
        || !kinds
            .and_then(|v| v[slice.tool].as_str())
            .is_some_and(|kind| kind.trim().eq_ignore_ascii_case(&slice.material))
    {
        return Err(Blocker::Filament);
    }
    check_limits(status, slice)
}

fn check_limits(status: &Value, slice: &Slice) -> Result<(), Blocker> {
    let motion = details::motion(status).ok_or(Blocker::Limits)?;
    let low = motion.minimum.ok_or(Blocker::Limits)?;
    let high = motion.maximum.ok_or(Blocker::Limits)?;
    for (axis, span) in slice.envelope.xyz.iter().enumerate() {
        if !span.fits(low[axis], high[axis])? {
            return Err(Blocker::Volume);
        }
    }
    let settings = &status["configfile"]["settings"];
    check_heater(&settings["heater_bed"], slice.envelope.bed, Blocker::Bed)?;
    for (index, targets) in slice.envelope.nozzles.iter().enumerate() {
        if targets.is_some() {
            check_heater(&settings[EXTRUDERS[index]], *targets, Blocker::Hotend)?;
        }
    }
    let selected = &settings[EXTRUDERS[slice.tool]];
    let floor = selected["min_extrude_temp"]
        .as_f64()
        .filter(|v| *v > 0.0)
        .ok_or(Blocker::Limits)?;
    let maximum = selected["max_temp"].as_f64().ok_or(Blocker::Limits)?;
    if !slice.envelope.extrusion.fits(floor, maximum)? {
        return Err(Blocker::Hotend);
    }
    Ok(())
}

fn check_heater(section: &Value, targets: Option<Span>, blocker: Blocker) -> Result<(), Blocker> {
    let min = section["min_temp"].as_f64().ok_or(Blocker::Limits)?;
    let max = section["max_temp"].as_f64().ok_or(Blocker::Limits)?;
    if min >= max || max <= 0.0 {
        return Err(Blocker::Limits);
    }
    if let Some(span) = targets
        && !span.fits(min, max)?
    {
        return Err(blocker);
    }
    Ok(())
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

async fn json(mut response: Response, status: StatusCode, limit: usize) -> Result<Value, Error> {
    if response.status() != status {
        return Err(Error::Unverified);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_transport| Error::Unverified)?
    {
        if body.len() + chunk.len() > limit {
            return Err(Error::Unverified);
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_malformed| Error::Unverified)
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
