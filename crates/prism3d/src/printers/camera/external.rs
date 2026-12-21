//! Manual workshop cameras. The card and the relay must agree on the
//! format even when the distinguishing query is hidden from the browser.

use serde::Serialize;
use url::Url;
use uuid::Uuid;

use super::{Discovery, Kind, View, bambu, kind, parse, shown, target};
use crate::error::{ApiError, ApiResult};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "text", rename_all = "lowercase")]
pub(in crate::printers) enum Format {
    #[default]
    Auto,
    Mjpeg,
    Snapshot,
}

impl Format {
    pub(in crate::printers) fn parse(value: &str) -> ApiResult<Self> {
        match value {
            "auto" => Ok(Self::Auto),
            "mjpeg" => Ok(Self::Mjpeg),
            "snapshot" => Ok(Self::Snapshot),
            _ => Err(ApiError::Refused("camera")),
        }
    }

    pub(in crate::printers) fn resolve(self, url: &Url) -> Option<Kind> {
        match (self, url.scheme()) {
            (Self::Mjpeg, "http" | "https") => Some(Kind::Mjpeg),
            (Self::Snapshot, "http" | "https") => Some(Kind::Snapshot),
            (Self::Auto, "http" | "https") if snapshot_path(url) => Some(Kind::Snapshot),
            (Self::Auto, _) => Some(kind(url)),
            _ => None,
        }
    }

    pub(super) fn view(self, saved: &str) -> Option<View> {
        let url = parse(saved)?;
        let kind = self.resolve(&url)?;
        Some(View {
            kind,
            revision: None,
            still_revision: None,
            shown: if kind == Kind::Snapshot {
                url.origin().ascii_serialization()
            } else {
                shown(&url)
            },
            mjpeg_fallback: false,
            orientation: None,
        })
    }
}

pub(in crate::printers) fn snapshot_path(url: &Url) -> bool {
    let path = url.path().trim_end_matches('/').to_ascii_lowercase();
    [".jpg", ".jpeg", "/snapshot"]
        .iter()
        .any(|ext| path.ends_with(ext))
        || url.query_pairs().any(|(name, value)| {
            name.eq_ignore_ascii_case("action") && value.eq_ignore_ascii_case("snapshot")
        })
}

#[derive(Clone, Debug, sqlx::FromRow)]
pub(in crate::printers) struct External {
    pub camera_url: Option<String>,
    pub camera_kind: Format,
    pub snapshot_url: Option<String>,
    pub camera_revision: Uuid,
    pub still_revision: Uuid,
}

/// Only administrators see this. Neither a path nor query from a still
/// endpoint is safe to display: both can carry an access token.
#[derive(Serialize)]
pub(in crate::printers) struct Config {
    custom: bool,
    kind: Format,
    #[serde(skip_serializing_if = "Option::is_none")]
    usb_id: Option<Uuid>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    auto_snapshot: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    snapshot: Option<String>,
}

impl External {
    pub(in crate::printers) fn config(&self, usb_id: Option<Uuid>) -> Option<Config> {
        let custom = self.camera_url.is_some();
        let snapshot = self
            .snapshot_url
            .as_deref()
            .and_then(parse)
            .map(|url| url.origin().ascii_serialization());
        (custom || snapshot.is_some() || usb_id.is_some()).then_some(Config {
            custom,
            kind: self.camera_kind,
            usb_id,
            auto_snapshot: self.camera_kind != Format::Auto
                && self
                    .camera_url
                    .as_deref()
                    .and_then(parse)
                    .is_some_and(|url| Format::Auto.resolve(&url) == Some(Kind::Snapshot)),
            snapshot,
        })
    }

    pub(in crate::printers) fn shown_for(
        &self,
        discovery: &Discovery,
        model: Option<&str>,
        address: &str,
        has_secret: bool,
    ) -> Option<View> {
        let mut view = if discovery.usb_id().is_some() {
            View {
                kind: Kind::Usb,
                shown: "USB camera".into(),
                revision: Some(self.camera_revision),
                still_revision: None,
                mjpeg_fallback: false,
                orientation: None,
            }
        } else if let Some(saved) = &self.camera_url {
            let mut primary = self.camera_kind.view(saved)?;
            primary.revision = Some(self.camera_revision);
            primary
        } else {
            let builtin = || has_secret.then(|| bambu::view(model?, address)).flatten();
            discovery.view().or_else(builtin).or_else(|| {
                let mut still = Format::Snapshot.view(self.snapshot_url.as_deref()?)?;
                still.revision = Some(self.still_revision);
                Some(still)
            })?
        };
        if self.snapshot_url.is_some() {
            view.still_revision = Some(self.still_revision);
        }
        Some(view)
    }

    /// A change to a snapshot-only format implicitly discards the old
    /// secondary address. Two explicitly submitted stills are ambiguous.
    pub(in crate::printers) fn set_format(
        &mut self,
        format: Option<Format>,
        separate: Option<Option<String>>,
    ) -> ApiResult<()> {
        if let Some(kind) = format {
            self.camera_kind = kind;
        }
        if let Some(saved) = &self.camera_url {
            let url = parse(saved)
                .filter(target::allowed)
                .ok_or(ApiError::Refused("camera"))?;
            let kind = self
                .camera_kind
                .resolve(&url)
                .ok_or(ApiError::Refused("camera"))?;
            if kind == Kind::Snapshot && matches!(separate, Some(Some(_))) {
                return Err(ApiError::Refused("camera"));
            }
            if kind == Kind::Snapshot {
                self.snapshot_url = None;
            }
        } else if self.camera_kind != Format::Auto {
            return Err(ApiError::Refused("camera"));
        }
        if let Some(url) = separate {
            self.snapshot_url = url;
        }
        Ok(())
    }
}
