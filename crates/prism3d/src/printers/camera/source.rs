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
use crate::printers::store;

#[derive(Clone)]
pub(in crate::printers) enum Source {
    Entered(Url),
    Discovered {
        url: Url,
        peer: std::net::IpAddr,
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
    /// Discovery grants interactive viewing, not automatic photography.
    pub(in crate::printers) fn allows_finish_photo(&self) -> bool {
        !matches!(self, Self::Discovered { .. })
    }

    pub(super) fn kind(&self) -> Kind {
        match self {
            Self::Entered(url) | Self::Discovered { url, .. } => kind(url),
            Self::Buddy { .. } => Kind::Rtsp,
            Self::Bambu { camera, .. } => camera.transport.kind(),
        }
    }

    pub(super) fn key(&self, salt: Uuid) -> Key {
        let hash = Sha256::new().chain_update(salt.as_bytes());
        let hash = match self {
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
            Self::Discovered { url, peer } => match self.kind() {
                Kind::Rtsp => rtsp::private(url, feed).await,
                Kind::Mjpeg => mjpeg::discovered(url, *peer, feed).await,
                Kind::Unsupported => Failure::Unsupported,
            },
            Self::Entered(url) => match self.kind() {
                Kind::Rtsp => rtsp::read(url, feed, None).await,
                Kind::Mjpeg => mjpeg::read(http, url, feed).await,
                Kind::Unsupported => Failure::Unsupported,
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
