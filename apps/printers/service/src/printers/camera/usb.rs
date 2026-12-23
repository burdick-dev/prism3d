//! Administrators select from devices visible to the printer service.
//! A browser can never supply a path, a capture option or a device number.

mod capture;
mod devices;

use axum::{Json, extract::State};
use serde::Serialize;
use uuid::Uuid;

use super::{Cameras, Failure, Feed};
use crate::app::AppState;
use crate::error::{ApiError, ApiResult};
use devices::Device;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Mode {
    Off,
    Linux,
    Pattern,
    Fixture,
}

#[derive(Serialize)]
pub(super) struct Inventory {
    devices: Vec<Device>,
}

pub(super) async fn list(State(state): State<AppState>) -> Json<Inventory> {
    Json(Inventory {
        devices: state.cameras.usb().devices().await,
    })
}

impl Cameras {
    /// USB access is a server deployment choice, never a browser setting.
    pub fn with_usb_mode(self, value: &str) -> Result<Self, String> {
        let mode = match value {
            "" | "off" => Mode::Off,
            "linux" => Mode::Linux,
            "test-pattern" => Mode::Pattern,
            _ => return Err("PRISM3D_USB_CAMERAS must be off, linux or test-pattern".into()),
        };
        Ok(self.with_usb(mode))
    }

    /// A hardware-free integration fixture. Unlike the Compose test pattern,
    /// this does not require an installed FFmpeg binary.
    #[doc(hidden)]
    #[must_use]
    pub fn with_usb_test_pattern(self) -> Self {
        self.with_usb(Mode::Fixture)
    }

    pub(in crate::printers) async fn usb_selection(&self, value: &str) -> ApiResult<String> {
        let id = value
            .parse::<Uuid>()
            .map_err(|_invalid| ApiError::Refused("usb_camera"))?;
        self.usb()
            .find(id)
            .await
            .ok_or(ApiError::Refused("usb_camera"))?;
        Ok(format!("usb:{id}"))
    }
}

impl Mode {
    async fn devices(self) -> Vec<Device> {
        match self {
            Self::Off => Vec::new(),
            Self::Linux => tokio::task::spawn_blocking(devices::connected)
                .await
                .unwrap_or_default(),
            Self::Pattern | Self::Fixture => vec![Device::pattern()],
        }
    }

    async fn find(self, id: Uuid) -> Option<Device> {
        self.devices().await.into_iter().find(|d| d.id == id)
    }

    pub(super) async fn read(self, id: Uuid, feed: &Feed) -> Failure {
        // Re-resolve on every open. A saved selection is never permission
        // to use whichever device happens to hold yesterday's video number.
        let Some(device) = self.find(id).await else {
            return Failure::Unreachable;
        };
        if self == Self::Fixture {
            return fixture(feed).await;
        }
        // The kernel can reuse a node between enumeration and FFmpeg
        // opening it. Verify the mapping after the first frame arrives.
        let verify = async {
            self.find(id)
                .await
                .is_some_and(|current| current.path == device.path)
        };
        capture::read(device.path.as_deref(), feed, verify).await
    }
}

async fn fixture(feed: &Feed) -> Failure {
    use super::pieces::{Keep, Piece};
    use super::still::Still;
    use bytes::Bytes;

    let mut jpeg = Vec::new();
    jpeg_encoder::Encoder::new(&mut jpeg, 85)
        .encode(&[96; 32 * 24 * 3], 32, 24, jpeg_encoder::ColorType::Rgb)
        .expect("fixed-size test frame");
    let bytes = Bytes::from(jpeg);
    loop {
        feed.keep_still(Still::Jpeg(bytes.clone()));
        feed.send(
            Piece::Frame {
                bytes: bytes.clone(),
                key: true,
            },
            Keep::After(0),
        );
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn test_mode_lists_only_the_pattern_and_does_not_enable_physical_cameras() {
        let registry = || Cameras::new(Duration::ZERO);
        assert!(registry().with_usb_mode("/dev/video0").is_err());
        for mode in ["", "off"] {
            let off = registry().with_usb_mode(mode).unwrap().usb();
            assert!(off.devices().await.is_empty());
            assert_eq!(
                off.read(Device::pattern().id, &Feed::new()).await,
                Failure::Unreachable
            );
        }
        let linux = registry().with_usb_mode("linux").unwrap().usb();
        assert_eq!(linux, Mode::Linux);
        // On hosts without a V4L2 backend, switching out of test mode
        // must invalidate a previously saved pattern, not keep streaming it.
        #[cfg(not(target_os = "linux"))]
        {
            assert!(linux.devices().await.is_empty());
            assert_eq!(
                linux.read(Device::pattern().id, &Feed::new()).await,
                Failure::Unreachable
            );
        }
        let pattern = registry().with_usb_mode("test-pattern").unwrap().usb();
        let devices = pattern.devices().await;
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].id, Device::pattern().id);
        assert!(devices[0].path.is_none());
        assert_eq!(
            pattern.read(Uuid::nil(), &Feed::new()).await,
            Failure::Unreachable
        );
    }
}
