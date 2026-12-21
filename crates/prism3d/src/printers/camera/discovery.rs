//! The relay and card resolve the same saved selection against the same
//! report. A pinned UID never falls back to a different camera.

use serde::Serialize;
use sqlx::types::Json;
use uuid::Uuid;

use super::{Kind, View, kind, parse};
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

impl Discovery {
    fn devices(&self) -> &[Webcam] {
        self.webcams.as_ref().map_or(&[], |list| list.0.as_slice())
    }

    fn selected(&self) -> Option<(usize, &Webcam)> {
        let uid = match self.camera_source.as_str() {
            "automatic" => self.automatic_camera.as_deref()?,
            source => source.strip_prefix("uid:")?,
        };
        self.devices()
            .iter()
            .enumerate()
            .find(|(_, camera)| camera.uid == uid && camera.enabled && camera.url.is_some())
    }

    pub fn source(&self) -> Option<super::source::Source> {
        let (_, camera) = self.selected()?;
        Some(super::source::Source::Discovered {
            url: parse(camera.url.as_deref()?)?,
            peer: camera.peer,
        })
    }

    pub fn view(&self) -> Option<View> {
        let (index, camera) = self.selected()?;
        Some(View {
            kind: kind(&parse(camera.url.as_deref()?)?),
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
                uid: camera.uid,
                name: camera.name,
                service: camera.service,
                enabled: camera.enabled,
                kind: camera.url.as_deref().and_then(parse).map(|url| kind(&url)),
            })
            .collect();
        Choices {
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
