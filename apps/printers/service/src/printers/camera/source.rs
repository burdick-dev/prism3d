//! A camera's private connection target, including the serial that a Bambu camera must prove.

use sha2::Digest;
use sha2::Sha256;
use tokio::time::{Instant, timeout_at};
use url::Url;
use uuid::Uuid;

use super::Cameras;
use super::Kind;
use super::bambu;
use super::chamber;
use super::failure::Failure;
use super::failure::Problem;
use super::kind;
use super::mjpeg;
use super::parse;
use super::pieces::Feed;
use super::rtsp;
use crate::BambuTrust;
use crate::printers::moonraker::webcams::webrtc::Endpoint;
use crate::printers::store;

#[derive(Clone)]
pub(in crate::printers) enum Source {
    Usb(Uuid),
    Entered(Url, Kind),
    Discovered {
        url: Url,
        peer: std::net::IpAddr,
    },
    Webrtc {
        endpoint: Endpoint,
        peer: std::net::IpAddr,
        revision: Uuid,
        uid: String,
        fallback: Option<Url>,
    },
    Buddy {
        id: Uuid,
        url: Url,
    },
    Bambu {
        camera: bambu::Camera,
        serial: Option<String>,
        access_code: String,
    },
}

/// A digest of the complete connection target, so the failure cache does not keep credentials.
pub(super) type Key = [u8; 32];

impl Source {
    /// Discovery grants interactive viewing, not lingering or automatic photography.
    pub(in crate::printers) fn discovered(&self) -> bool {
        matches!(self, Self::Discovered { .. } | Self::Webrtc { .. })
    }

    pub(super) fn fallback(&self) -> Option<Self> {
        let Self::Webrtc {
            fallback: Some(url),
            peer,
            ..
        } = self
        else {
            return None;
        };
        Some(Self::Discovered {
            url: url.clone(),
            peer: *peer,
        })
    }

    pub(super) fn kind(&self) -> Kind {
        match self {
            Self::Usb(_) => Kind::Usb,
            Self::Webrtc { .. } => Kind::Webrtc,
            Self::Entered(_, kind) => *kind,
            Self::Discovered { url, .. } => kind(url),
            Self::Buddy { .. } => Kind::Rtsp,
            Self::Bambu { camera, .. } => camera.transport.kind(),
        }
    }

    pub(super) fn key(&self, salt: Uuid) -> Key {
        let hash = Sha256::new().chain_update(salt.as_bytes());
        let hash = match self {
            Self::Usb(id) => hash.chain_update([5]).chain_update(id.as_bytes()),
            // A fresh revision is issued whenever the private report changes.
            Self::Webrtc { revision, uid, .. } => hash
                .chain_update([4])
                .chain_update(revision.as_bytes())
                .chain_update(uid),
            Self::Entered(url, kind) => hash
                .chain_update([0, *kind as u8])
                .chain_update(url.as_str()),
            Self::Discovered { url, peer } => hash
                .chain_update([3])
                .chain_update(peer.to_string())
                .chain_update(url.as_str()),
            // Never reuse another binding's frames, even at the same LAN address.
            Self::Buddy { id, url } => hash
                .chain_update([2])
                .chain_update(id.as_bytes())
                .chain_update(url.as_str()),
            Self::Bambu {
                camera,
                serial,
                access_code,
            } => {
                let serial = serial.as_deref().unwrap_or_default();
                hash.chain_update([1])
                    .chain_update(serial.len().to_be_bytes())
                    .chain_update(serial)
                    .chain_update(access_code.len().to_be_bytes())
                    .chain_update(access_code)
                    .chain_update(camera.url.as_str())
            }
        };
        hash.finalize().into()
    }

    pub(super) async fn read(
        &self,
        fixture: Option<std::net::SocketAddr>,
        trust: &BambuTrust,
        usb: super::usb::Mode,
        feed: &Feed,
        testing: bool,
    ) -> Failure {
        match self {
            Self::Usb(id) => usb.read(*id, feed).await,
            Self::Buddy { url, .. } => rtsp::private(url, feed).await,
            Self::Webrtc { endpoint, peer, .. } => endpoint.read(*peer, feed).await,
            Self::Discovered { url, peer } => match self.kind() {
                Kind::Rtsp => rtsp::private(url, feed).await,
                Kind::Mjpeg => mjpeg::discovered(url, *peer, feed).await,
                Kind::Unsupported | Kind::Webrtc | Kind::Snapshot | Kind::Usb => {
                    Failure::Unsupported
                }
            },
            Self::Entered(url, kind) => manual(url, *kind, fixture, feed, testing).await,
            Self::Bambu {
                camera,
                serial,
                access_code,
            } => {
                let url = &camera.url;
                let Some(serial) = serial.as_deref().filter(|serial| !serial.trim().is_empty())
                else {
                    return Problem::new(Failure::Certificate, "no configured printer serial")
                        .logged(url);
                };
                let tls = trust.config(serial);
                match camera.transport {
                    bambu::Transport::Rtsp => {
                        rtsp::read(url, feed, Some(rtsp::BambuLogin { tls, access_code })).await
                    }
                    bambu::Transport::Jpeg => chamber::read(url, feed, tls, access_code).await,
                }
            }
        }
    }
}

async fn manual(
    url: &Url,
    kind: Kind,
    fixture: Option<std::net::SocketAddr>,
    feed: &Feed,
    testing: bool,
) -> Failure {
    if kind == Kind::Unsupported {
        return Failure::Unsupported;
    }
    let peer = match super::target::resolve(url, fixture).await {
        Ok(peer) => peer,
        Err(error) => return error,
    };
    match kind {
        Kind::Rtsp => {
            let mut pinned = url.clone();
            if pinned.set_ip_host(peer).is_err() {
                return Failure::Unsupported;
            }
            if testing {
                rtsp::private(&pinned, feed).await
            } else {
                rtsp::read(&pinned, feed, None).await
            }
        }
        Kind::Mjpeg => {
            let (bare, _) = super::credentials(url);
            let Some(client) = super::pinned_http(&bare, peer) else {
                return Failure::Unsupported;
            };
            let Ok(http) = client.connect_timeout(super::WAIT).build() else {
                return Failure::Unreachable;
            };
            mjpeg::read(&http, url, feed, testing).await
        }
        Kind::Snapshot => super::snapshot::poll(url, peer, feed).await,
        _ => Failure::Unsupported,
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(in crate::printers) enum Purpose {
    Viewing,
    Still,
}

/// An explicit still endpoint owns snapshots even if the live feed is
/// already playing. Do not fall back to a different source on failure.
pub(in crate::printers) async fn of_printer(
    pool: &crate::database::Pool,
    cameras: &Cameras,
    id: Uuid,
    purpose: Purpose,
) -> Result<Option<Source>, sqlx::Error> {
    Ok(store::camera(pool, id)
        .await?
        .and_then(|saved| select(saved, cameras, purpose)))
}

/// Read the revision and target together. Discovered cameras are for interactive viewing only.
async fn automatic_still(
    pool: &crate::database::Pool,
    cameras: &Cameras,
    printer: Uuid,
    plate: Option<(Uuid, Uuid)>,
) -> Option<(Uuid, Source)> {
    let saved = store::camera(pool, printer).await.ok()??;
    // Recheck consent and the exact preparation job or reviewed bed in
    // the same read that selects the target, just before opening the relay.
    if let Some((calibration, context)) = plate
        && (saved.automatic_revision != Some(calibration) || saved.automatic_context != context)
    {
        return None;
    }
    let revision = saved.external.still_revision;
    let source = select(saved, cameras, Purpose::Still)?;
    (!source.discovered()).then_some((revision, source))
}

/// Retain only the revision with the captured image, never its credentials.
pub(in crate::printers) async fn finish_frame(
    pool: &crate::database::Pool,
    cameras: &Cameras,
    printer: Uuid,
) -> Option<(Uuid, bytes::Bytes)> {
    let (revision, source) = automatic_still(pool, cameras, printer, None).await?;
    Some((revision, cameras.snapshot(&source).await.ok()?))
}

/// Layers and advisory checks must not use a picture held before the request.
pub(in crate::printers) async fn fresh_frame(
    pool: &crate::database::Pool,
    cameras: &Cameras,
    printer: Uuid,
    revision: Uuid,
    plate: Option<(Uuid, Uuid)>,
) -> Option<bytes::Bytes> {
    let triggered = Instant::now();
    let lookup = automatic_still(pool, cameras, printer, plate);
    let (current, source) = timeout_at(triggered + super::WAIT, lookup).await.ok()??;
    if current != revision {
        return None;
    }
    cameras.fresh_snapshot(&source, triggered).await
}

pub(super) fn builtin(saved: &store::CameraSource, cameras: &Cameras) -> Option<Source> {
    Some(Source::Bambu {
        camera: bambu::place(
            saved.model.as_deref()?,
            &saved.address,
            cameras.bambu_port(),
        )?,
        serial: saved.serial.clone(),
        access_code: saved.secret.clone()?,
    })
}

pub(super) fn select(
    saved: store::CameraSource,
    cameras: &Cameras,
    purpose: Purpose,
) -> Option<Source> {
    let still = || {
        let url = parse(saved.external.snapshot_url.as_deref()?)?;
        Some(Source::Entered(url, Kind::Snapshot))
    };
    if purpose == Purpose::Still && saved.external.snapshot_url.is_some() {
        return still();
    }
    if let Some(usb) = saved.discovery.usb_id() {
        return Some(Source::Usb(usb));
    }
    if let Some(custom) = saved.external.camera_url {
        let url = parse(&custom)?;
        let kind = saved.external.camera_kind.resolve(&url)?;
        return Some(Source::Entered(url, kind));
    }
    saved
        .discovery
        .source()
        .or_else(|| builtin(&saved, cameras))
        .or_else(still)
}
