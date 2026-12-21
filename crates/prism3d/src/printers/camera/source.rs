//! A camera's private connection target, including the serial that a Bambu camera must prove.

use sha2::Digest;
use sha2::Sha256;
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
    Entered(Url),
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
            Self::Webrtc { .. } => Kind::Webrtc,
            Self::Entered(url) | Self::Discovered { url, .. } => kind(url),
            Self::Buddy { .. } => Kind::Rtsp,
            Self::Bambu { camera, .. } => camera.transport.kind(),
        }
    }

    pub(super) fn key(&self, salt: Uuid) -> Key {
        let hash = Sha256::new().chain_update(salt.as_bytes());
        let hash = match self {
            // A fresh revision is issued whenever the private report changes.
            Self::Webrtc { revision, uid, .. } => hash
                .chain_update([4])
                .chain_update(revision.as_bytes())
                .chain_update(uid),
            Self::Entered(url) => hash.chain_update([0]).chain_update(url.as_str()),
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
        http: &reqwest::Client,
        trust: &BambuTrust,
        feed: &Feed,
    ) -> Failure {
        match self {
            Self::Buddy { url, .. } => rtsp::private(url, feed).await,
            Self::Webrtc { endpoint, peer, .. } => endpoint.read(*peer, feed).await,
            Self::Discovered { url, peer } => match self.kind() {
                Kind::Rtsp => rtsp::private(url, feed).await,
                Kind::Mjpeg => mjpeg::discovered(url, *peer, feed).await,
                Kind::Unsupported | Kind::Webrtc => Failure::Unsupported,
            },
            Self::Entered(url) => match self.kind() {
                Kind::Rtsp => rtsp::read(url, feed, None).await,
                Kind::Mjpeg => mjpeg::read(http, url, feed).await,
                Kind::Unsupported | Kind::Webrtc => Failure::Unsupported,
            },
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

/// The camera saved for a printer, or its Bambu camera if there is no override.
pub(in crate::printers) async fn of_printer(
    pool: &sqlx::PgPool,
    cameras: &Cameras,
    id: Uuid,
) -> Result<Option<Source>, sqlx::Error> {
    Ok(store::camera(pool, id)
        .await?
        .and_then(|source| match source.saved {
            Some(saved) => parse(&saved).map(Source::Entered),
            None => {
                if let Some(camera) = source.discovery.source() {
                    return Some(camera);
                }
                let camera = bambu::place(
                    source.model.as_deref()?,
                    &source.address,
                    cameras.bambu_port(),
                )?;
                Some(Source::Bambu {
                    camera,
                    serial: source.serial,
                    access_code: source.secret?,
                })
            }
        }))
}
