//! Import the native clips a slicer asked the printer to make. Never enable recording or
//! infer which job a file belongs to from its name or the printer's local clock.

use std::collections::HashSet;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::types::chrono::NaiveDateTime;
use tokio::time::timeout;

use super::ftps::{self, Files, Listing};
use crate::BambuTrust;
use crate::printers::protocol::Protocol;
use crate::printers::store::Connection;

const DIRECTORY: &str = "/timelapse";
const MAX_BYTES: u64 = 128 * 1024 * 1024;
const MAX_LISTING: u64 = 1024 * 1024;
const MAX_ENTRIES: usize = 4096;
const LIST_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);
const INVALID_LIST: &str = "invalid_listing";

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Recording {
    pub name: String,
    pub size: u64,
    /// Seconds since the Unix epoch. Only MLSD's Modify fact is known to be UTC.
    pub modified: Option<i64>,
}

impl Recording {
    fn eligible(&self) -> bool {
        (1..=MAX_BYTES).contains(&self.size) && clip_name(&self.name)
    }
}

/// Keep all candidates. A changed size on a name already present is not a new recording.
pub fn new_recordings(before: &[Recording], after: &[Recording]) -> Vec<Recording> {
    let previous: HashSet<_> = before.iter().map(|r| r.name.to_ascii_lowercase()).collect();
    after
        .iter()
        .filter(|r| r.eligible() && !previous.contains(&r.name.to_ascii_lowercase()))
        .cloned()
        .collect()
}

pub async fn list(
    connection: &Connection,
    trust: &BambuTrust,
    port: Option<u16>,
) -> Result<Vec<Recording>, &'static str> {
    let (_, recordings) = snapshot(connection, trust, port).await?;
    Ok(recordings)
}

/// Recheck a saved selection against a fresh, complete listing on the same connection as RETR.
pub async fn fetch(
    connection: &Connection,
    trust: &BambuTrust,
    port: Option<u16>,
    recording: &Recording,
) -> Result<Vec<u8>, &'static str> {
    if !recording.eligible() {
        return Err("invalid_recording");
    }
    let (mut files, recordings) = snapshot(connection, trust, port).await?;
    if !recordings.contains(recording) {
        return Err("recording_changed");
    }
    let path = format!("{DIRECTORY}/{}", recording.name);
    timeout(DOWNLOAD_TIMEOUT, files.download(&path, recording.size))
        .await
        .map_err(|_elapsed| "timeout")?
        .ok_or("download_failed")
}

async fn snapshot(
    connection: &Connection,
    trust: &BambuTrust,
    port: Option<u16>,
) -> Result<(Files, Vec<Recording>), &'static str> {
    if connection.protocol != Protocol::Bambu {
        return Err("unsupported_printer");
    }
    timeout(LIST_TIMEOUT, async {
        let mut files = Files::open(connection.target(), trust, port.unwrap_or(ftps::PORT))
            .await
            .ok_or("connection_failed")?;
        let (format, text) = files
            .listing(DIRECTORY, MAX_LISTING)
            .await
            .ok_or("listing_failed")?;
        Ok((files, parse(format, &text)?))
    })
    .await
    .map_err(|_elapsed| "timeout")?
}

/// Timestamp-style AVI and MP4 basenames only. No paths, control characters or extra suffixes.
fn clip_name(name: &str) -> bool {
    let Some((stem, extension)) = name.split_once('.') else {
        return false;
    };
    name.len() <= 255
        && (extension.eq_ignore_ascii_case("avi") || extension.eq_ignore_ascii_case("mp4"))
        && stem.starts_with(|c: char| c.is_ascii_alphanumeric())
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn parse(format: Listing, text: &str) -> Result<Vec<Recording>, &'static str> {
    if !complete(text) {
        return Err(INVALID_LIST);
    }
    let mut recordings = Vec::new();
    let mut seen = HashSet::new();
    for (index, line) in text.lines().enumerate() {
        if index >= MAX_ENTRIES {
            return Err(INVALID_LIST);
        }
        let entry = match format {
            Listing::Mlsd => mlsd(line)?,
            Listing::List => unix_list(line)?,
        };
        let Some(recording) = entry else {
            continue;
        };
        if !seen.insert(recording.name.to_ascii_lowercase()) {
            return Err(INVALID_LIST);
        }
        if recording.eligible() {
            recordings.push(recording);
        }
    }
    Ok(recordings)
}

fn complete(text: &str) -> bool {
    (text.is_empty() || text.ends_with('\n'))
        && !text.lines().any(|line| line.contains(['\r', '\0']))
}

/// RFC 3659: semicolon-terminated facts, one space, then the unmodified name.
fn mlsd(line: &str) -> Result<Option<Recording>, &'static str> {
    let (facts, name) = line.split_once(' ').ok_or(INVALID_LIST)?;
    let mut kind = None;
    let mut size = None;
    let mut modified = None;
    for fact in facts.strip_suffix(';').ok_or(INVALID_LIST)?.split(';') {
        let (key, value) = fact.split_once('=').ok_or(INVALID_LIST)?;
        let field = match key.to_ascii_lowercase().as_str() {
            "type" => &mut kind,
            "size" => &mut size,
            "modify" => &mut modified,
            _ => continue,
        };
        if field.replace(value).is_some() {
            return Err(INVALID_LIST);
        }
    }
    if !kind.ok_or(INVALID_LIST)?.eq_ignore_ascii_case("file") {
        return Ok(None);
    }
    regular_file(name, size, modified.and_then(utc_seconds))
}

fn utc_seconds(value: &str) -> Option<i64> {
    let (seconds, fraction) = value.split_once('.').unwrap_or((value, "0"));
    if seconds.len() != 14 || !decimal(seconds) || !decimal(fraction) {
        return None;
    }
    let date = NaiveDateTime::parse_from_str(seconds, "%Y%m%d%H%M%S").ok()?;
    Some(date.and_utc().timestamp())
}

/// Unix LIST gives a local time without an offset and often omits the year.
fn unix_list(line: &str) -> Result<Option<Recording>, &'static str> {
    if line.starts_with("total ") {
        return Ok(None);
    }
    let mut fields = line.split_ascii_whitespace();
    let mode = fields.next().ok_or(INVALID_LIST)?;
    if mode.len() != 10 || !mode.starts_with(['-', 'd', 'l']) {
        return Err(INVALID_LIST);
    }
    // Skip link count, owner, group, then month, day and time/year after size.
    let size = fields.nth(3).ok_or(INVALID_LIST)?;
    let name = fields.nth(3).ok_or(INVALID_LIST)?;
    if !mode.starts_with('-') || fields.next().is_some() || !line.ends_with(name) {
        return Ok(None);
    }
    regular_file(name, Some(size), None)
}

fn decimal(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn regular_file(
    name: &str,
    size: Option<&str>,
    modified: Option<i64>,
) -> Result<Option<Recording>, &'static str> {
    if !clip_name(name) {
        return Ok(None);
    }
    let bytes = size.filter(|s| decimal(s)).ok_or(INVALID_LIST)?;
    Ok(Some(Recording {
        name: name.to_owned(),
        size: bytes.parse().map_err(|_invalid| INVALID_LIST)?,
        modified,
    }))
}

#[cfg(test)]
#[path = "timelapse_tests.rs"]
mod tests;
