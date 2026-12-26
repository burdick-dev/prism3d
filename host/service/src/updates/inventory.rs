//! Compare one installation with its channel's immutable product matrix.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, Datelike, NaiveDate};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::Product;

mod locations;

const MARKER: &str = "<!-- prism3d-release-v1:";
const LEGACY: &str = "0.1.0-alpha.1";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(super) struct Update {
    pub(super) version: String,
    pub(super) notes: String,
    pub(super) upgrade: Upgrade,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(super) struct Upgrade {
    pub(super) backup_required: bool,
    pub(super) breaking_changes: bool,
    pub(super) manual_steps: String,
    pub(super) migration: String,
    pub(super) recovery: String,
    pub(super) supported_from: Vec<String>,
}

#[derive(Debug, Error)]
pub(super) enum Invalid {
    #[error("Unsupported installed version")]
    Version,
    #[error("Missing published channel")]
    Missing,
    #[error("Published version is older than the installation")]
    Stale,
    #[error("Ambiguous or invalid GitHub release")]
    Release,
    #[error("Invalid release manifest")]
    Manifest,
    #[error("Inconsistent package evidence")]
    Package,
    #[error("Incomplete upgrade guidance")]
    Guidance,
    #[error("Invalid release JSON")]
    Json(#[from] serde_json::Error),
    #[error("Invalid manifest encoding")]
    Encoding(#[from] base64::DecodeError),
    #[error("Invalid release date")]
    Date(#[from] chrono::ParseError),
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Channel {
    Alpha,
    Beta,
    Stable,
}

// A tag can fill 128 bytes including `v`. Compare canonical decimal digits
// by length then lexically so even a 100-digit revision cannot overflow.
type Key<'a> = [(usize, &'a str); 4];

fn decimal(text: &str) -> bool {
    !text.is_empty()
        && (text == "0" || !text.starts_with('0'))
        && text.bytes().all(|b| b.is_ascii_digit())
}

fn split_channel(text: &str) -> Option<(&str, Channel, &str)> {
    match text.split_once('-') {
        None => Some((text, Channel::Stable, "0")),
        Some((line, suffix)) => match suffix.split_once('.')? {
            ("alpha", n) if n != "0" => Some((line, Channel::Alpha, n)),
            ("beta", n) if n != "0" => Some((line, Channel::Beta, n)),
            _ => None,
        },
    }
}

fn version(text: &str) -> Option<(Channel, Key<'_>)> {
    if text == LEGACY {
        return Some((Channel::Alpha, Key::default()));
    }
    let (line, channel, counter) = split_channel(text)?;
    let (year, rest) = line.split_once('.')?;
    let (month, revision) = rest.split_once('.')?;
    let fields = [year, month, revision, counter];
    let valid = text.len() <= 127
        && year.len() == 4
        && fields.into_iter().all(decimal)
        && month.parse::<u8>().is_ok_and(|m| (1..=12).contains(&m));
    valid.then_some((channel, fields.map(|n| (n.len(), n))))
}

pub(super) fn supported(version_text: &str) -> bool {
    version(version_text).is_some()
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    immutable: bool,
    prerelease: bool,
    published_at: Option<String>,
    target_commitish: Option<String>,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    digest: Option<String>,
}

fn resembles(tag: &str, channel: Channel) -> bool {
    match channel {
        Channel::Alpha => tag.contains("-alpha"),
        Channel::Beta => tag.contains("-beta"),
        Channel::Stable => !tag.contains('-') || tag.contains("-stable"),
    }
}

// Select before validating the evidence. A broken latest release must not
// make an older, individually valid release appear current.
fn latest(items: &[Release], channel: Channel) -> Result<(Key<'_>, &Release), Invalid> {
    let mut candidates = BTreeMap::new();
    for item in items.iter().filter(|item| !item.draft) {
        let tag = &item.tag_name;
        let key = match tag.strip_prefix('v').and_then(version) {
            Some((found, key)) if found == channel => key,
            None if resembles(tag, channel) => return Err(Invalid::Release),
            _ => continue,
        };
        if candidates.insert(key, item).is_some() {
            return Err(Invalid::Release);
        }
    }
    candidates.pop_last().ok_or(Invalid::Missing)
}

impl Release {
    fn published(&self, channel: Channel) -> Result<NaiveDate, Invalid> {
        if !self.immutable || self.prerelease == (channel == Channel::Stable) {
            return Err(Invalid::Release);
        }
        let time = self.published_at.as_deref().ok_or(Invalid::Release)?;
        Ok(DateTime::parse_from_rfc3339(time)?.date_naive())
    }

    fn digest(&self, name: &str) -> Option<&str> {
        let mut matches = self.assets.iter().filter(|asset| asset.name == name);
        let asset = matches.next()?;
        if matches.next().is_some() || asset.state != "uploaded" {
            return None;
        }
        asset.digest.as_deref()
    }

    fn manifest(&self) -> Result<Manifest, Invalid> {
        let body = self.body.as_deref().ok_or(Invalid::Manifest)?;
        if body.matches(MARKER).count() != 1 {
            return Err(Invalid::Manifest);
        }
        let last = body.lines().next_back().ok_or(Invalid::Manifest)?;
        let marker = last.strip_prefix(MARKER).ok_or(Invalid::Manifest)?;
        let payload = marker.strip_suffix(" -->").ok_or(Invalid::Manifest)?;
        let bytes = STANDARD.decode(payload)?;
        let hash = Sha256::digest(&bytes);
        let hex: String = hash.iter().map(|b| format!("{b:02x}")).collect();
        if self.digest("release.json") != Some(&format!("sha256:{hex}")) {
            return Err(Invalid::Manifest);
        }
        let manifest: Manifest = serde_json::from_slice(&bytes)?;
        if canonical(&manifest)? != bytes {
            return Err(Invalid::Manifest);
        }
        Ok(manifest)
    }
}

// Match tools.release.manifest.encoded: sorted fields, ASCII escapes and a
// final newline. This also rejects duplicate map keys and unrecognised fields.
fn canonical(manifest: &Manifest) -> Result<Vec<u8>, Invalid> {
    let mut bytes = Vec::new();
    for unit in serde_json::to_string_pretty(manifest)?.encode_utf16() {
        match u8::try_from(unit) {
            Ok(b @ 0..=126) => bytes.push(b),
            _ => bytes.extend(format!("\\u{unit:04x}").bytes()),
        }
    }
    bytes.push(b'\n');
    Ok(bytes)
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    channel: Channel,
    products: Products,
    schema: u8,
    sha: String,
    support: BTreeMap<String, Package>,
    tag: String,
    verified_on: String,
}

#[derive(Serialize, Deserialize)]
struct Products {
    filament: Package,
    printers: serde_json::Value,
    projects: serde_json::Value,
    workshop: Package,
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Status {
    Updated,
    Unchanged,
}

#[derive(Serialize, Deserialize)]
struct Package {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    distributions: Vec<String>,
    downloads: BTreeMap<String, Download>,
    oci: BTreeMap<String, String>,
    sha: String,
    status: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    upgrade: Option<Upgrade>,
    version: String,
}

#[derive(Serialize, Deserialize)]
struct Download {
    digest: String,
    url: String,
}

fn hex(text: &str, digits: usize) -> bool {
    text.len() == digits && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn digest(text: &str) -> bool {
    text.strip_prefix("sha256:").is_some_and(|s| hex(s, 64))
}

impl Package {
    fn check(&self, matrix: &Manifest, latest: Key<'_>) -> Result<Key<'_>, Invalid> {
        let (channel, key) = version(&self.version).ok_or(Invalid::Package)?;
        let valid = match self.status {
            Status::Updated => key == latest && self.sha == matrix.sha,
            Status::Unchanged => key < latest && hex(&self.sha, 40),
        };
        if self.version == LEGACY || channel != matrix.channel || !valid {
            return Err(Invalid::Package);
        }
        Ok(key)
    }

    fn evidence(&self, item: &Release, product: Product) -> Result<(), Invalid> {
        let chart_ref = "charts/prism3d";
        let workshop = ["prism3d", "prism3d-usb", "prism3d-projects", chart_ref];
        let (chart, refs): (&str, &[&str]) = match product {
            Product::Prism3D => ("prism3d", &workshop),
            Product::Filament => ("filament", &["prism3d-filament", "charts/filament"]),
        };
        let v = &self.version;
        let owner = locations::publisher(&item.tag_name);
        let valid = refs.iter().all(|name| {
            let key = format!("ghcr.io/{owner}/{name}:{v}");
            self.oci.get(&key).is_some_and(|d| digest(d))
        });
        if !valid
            || self.oci.len() != refs.len()
            || self.distributions != ["compose", "helm"]
            || self.downloads.len() != 2
            || !self.download(item, owner, &format!("{chart}-{v}.tgz"))
            || !self.download(item, owner, &format!("{chart}-compose-{v}.tar.gz"))
        {
            return Err(Invalid::Package);
        }
        Ok(())
    }

    fn download(&self, item: &Release, owner: &str, name: &str) -> bool {
        self.downloads.get(name).is_some_and(|file| {
            file.url == locations::download(owner, &self.version, name)
                && digest(&file.digest)
                && (self.status == Status::Unchanged || item.digest(name) == Some(&file.digest))
        })
    }
}

impl Manifest {
    fn verify(&self, item: &Release, channel: Channel, day: NaiveDate) -> Result<(), Invalid> {
        let date = self.verified_on.parse::<NaiveDate>()?;
        let commit = item.target_commitish.as_ref().filter(|s| hex(s, 40));
        if (self.schema, &self.tag, self.channel) != (1, &item.tag_name, channel)
            || !hex(&self.sha, 40)
            || commit.is_some_and(|s| s != &self.sha)
            || !(1..=9999).contains(&date.year())
            || date > day
            || date.to_string() != self.verified_on
        {
            return Err(Invalid::Manifest);
        }
        Ok(())
    }

    fn selected(&self, product: Product, latest: Key<'_>) -> Result<(&Package, Key<'_>), Invalid> {
        let p = &self.products;
        let unavailable = serde_json::json!({"status": "unavailable"});
        if self.support.len() != 1
            || p.printers != unavailable
            || p.projects != unavailable
            || (p.workshop.status == Status::Unchanged && p.filament.status == Status::Unchanged)
        {
            return Err(Invalid::Package);
        }
        let postgres = self.support.get("postgres").ok_or(Invalid::Package)?;
        postgres.check(self, latest)?;
        let workshop = p.workshop.check(self, latest)?;
        let filament = p.filament.check(self, latest)?;
        Ok(match product {
            Product::Prism3D => (&p.workshop, workshop),
            Product::Filament => (&p.filament, filament),
        })
    }
}

fn alpha(policy: &Upgrade) -> bool {
    policy.breaking_changes
        && policy.backup_required
        && policy.supported_from.is_empty()
        && policy.migration == "fresh install only"
        && policy.manual_steps
            == "Preserve data and keys. Install into new databases; do not migrate an older alpha in place."
        && policy.recovery
            == "Keep the old installation and restore its matching backup with its original version."
}

fn guidance(package: &Package, channel: Channel) -> Result<Upgrade, Invalid> {
    let policy = package.upgrade.as_ref().ok_or(Invalid::Guidance)?;
    let steps = [&policy.manual_steps, &policy.migration, &policy.recovery];
    let mut fields = steps.into_iter().chain(&policy.supported_from);
    if fields.any(|s| s.trim().is_empty()) || (channel == Channel::Alpha && !alpha(policy)) {
        return Err(Invalid::Guidance);
    }
    Ok(policy.clone())
}

pub(super) fn compare(
    bytes: &[u8],
    product: Product,
    installed: &str,
) -> Result<Option<Update>, Invalid> {
    let (channel, current) = version(installed).ok_or(Invalid::Version)?;
    let items: Vec<Release> = serde_json::from_slice(bytes)?;
    let (latest, item) = latest(&items, channel)?;
    let day = item.published(channel)?;
    if latest == Key::default() {
        if item.assets.iter().any(|a| a.name == "release.json")
            || item.body.as_ref().is_some_and(|b| b.contains(MARKER))
        {
            return Err(Invalid::Manifest);
        }
        return (current == latest).then_some(None).ok_or(Invalid::Stale);
    }
    let matrix = item.manifest()?;
    matrix.verify(item, channel, day)?;
    let (package, available) = matrix.selected(product, latest)?;
    package.evidence(item, product)?;
    let upgrade = guidance(package, channel)?;
    match available.cmp(&current) {
        Ordering::Less => Err(Invalid::Stale),
        Ordering::Equal => Ok(None),
        Ordering::Greater => Ok(Some(Update {
            version: package.version.clone(),
            notes: locations::notes(&package.version),
            upgrade,
        })),
    }
}

#[cfg(test)]
mod tests;
