//! The relay and card resolve the same saved selection against the same
//! report. A pinned UID never falls back to a different camera.

use serde::Serialize;
use sqlx::types::Json;
use uuid::Uuid;

use super::{Kind, View, kind, parse, source::Source};
use crate::printers::moonraker::webcams::Webcam;

#[derive(Clone, Debug, sqlx::FromRow)]
pub(in crate::printers) struct Discovery {
    camera_source: String,
    automatic_camera: Option<String>,
    webcams: Option<Json<Vec<Webcam>>>,
    webcam_revision: Uuid,
}

#[derive(Serialize)]
pub(in crate::printers) struct Choices {
    revision: Uuid,
    source: String,
    automatic: Option<String>,
    cameras: Vec<Choice>,
}

#[derive(Serialize)]
struct Choice {
    uid: String,
    name: String,
    service: String,
    enabled: bool,
    kind: Option<Kind>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    mjpeg_fallback: bool,
}

impl Webcam {
    fn kind(&self) -> Option<Kind> {
        if self.signaling.is_some() {
            return Some(Kind::Webrtc);
        }
        self.url.as_deref().and_then(parse).map(|url| kind(&url))
    }

    fn mjpeg_fallback(&self) -> bool {
        self.signaling.is_some() && self.url.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(in crate::printers) struct Orientation {
    rotation: u16,
    flip_horizontal: bool,
    flip_vertical: bool,
    aspect_ratio: Option<String>,
    /// Changes when the list or selected device changes, even if the
    /// camera name and transport are the same. Never contains a URL or UID.
    revision: String,
}

impl Orientation {
    /// Overlay clients need the transform but not the private report revision.
    pub(super) fn transform(&self, rotation: Option<i16>) -> serde_json::Value {
        serde_json::json!({
            "rotation": rotation.map_or(i32::from(self.rotation), i32::from),
            "flip_horizontal": self.flip_horizontal,
            "flip_vertical": self.flip_vertical,
            "aspect_ratio": self.aspect_ratio,
        })
    }
}

impl Discovery {
    pub(in crate::printers) fn usb_id(&self) -> Option<Uuid> {
        self.camera_source.strip_prefix("usb:")?.parse().ok()
    }

    fn devices(&self) -> &[Webcam] {
        self.webcams.as_ref().map_or(&[], |list| list.0.as_slice())
    }

    fn selected(&self) -> Option<(usize, &Webcam)> {
        let uid = match self.camera_source.as_str() {
            "automatic" => self.automatic_camera.as_deref()?,
            source => source.strip_prefix("uid:")?,
        };
        self.find(uid)
    }

    fn find(&self, uid: &str) -> Option<(usize, &Webcam)> {
        self.devices()
            .iter()
            .enumerate()
            .find(|(_, camera)| camera.uid == uid && camera.playable())
    }

    pub fn source(&self) -> Option<Source> {
        let (_, camera) = self.selected()?;
        self.device_source(camera)
    }

    /// Test the draft choice against the current private report, never a browser-supplied URL.
    pub(super) fn candidate(&self, uid: Option<&str>) -> Option<Source> {
        let uid = uid.or(self.automatic_camera.as_deref())?;
        let (_, camera) = self.find(uid)?;
        self.device_source(camera)
    }

    fn device_source(&self, camera: &Webcam) -> Option<Source> {
        if let Some(endpoint) = &camera.signaling {
            return Some(Source::Webrtc {
                endpoint: endpoint.clone(),
                peer: camera.peer,
                revision: self.webcam_revision,
                uid: camera.uid.clone(),
                fallback: camera.url.as_deref().and_then(parse),
            });
        }
        Some(Source::Discovered {
            url: parse(camera.url.as_deref()?)?,
            peer: camera.peer,
        })
    }

    pub fn view(&self) -> Option<View> {
        let (index, camera) = self.selected()?;
        Some(View {
            kind: camera.kind()?,
            revision: None,
            still_revision: None,
            mjpeg_fallback: camera.mjpeg_fallback(),
            shown: camera.name.clone(),
            orientation: Some(Orientation {
                rotation: camera.rotation,
                flip_horizontal: camera.flip_horizontal,
                flip_vertical: camera.flip_vertical,
                aspect_ratio: camera.aspect_ratio.clone(),
                revision: format!("{}:{index}", self.webcam_revision),
            }),
        })
    }

    pub fn choices(self, custom: bool) -> Choices {
        let cameras = self
            .webcams
            .map(|list| list.0)
            .unwrap_or_default()
            .into_iter()
            .map(|camera| Choice {
                kind: camera.kind(),
                mjpeg_fallback: camera.mjpeg_fallback(),
                uid: camera.uid,
                name: camera.name,
                service: camera.service,
                enabled: camera.enabled,
            })
            .collect();
        Choices {
            revision: self.webcam_revision,
            source: if custom {
                "custom".into()
            } else {
                self.camera_source
            },
            automatic: self.automatic_camera,
            cameras,
        }
    }
}
