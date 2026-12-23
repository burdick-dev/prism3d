//! What a person enters when adding or editing a printer: trimmed, checked, and for an edit,
//! whether the saved value is kept, replaced, or forgotten.

use serde::Deserialize;

use super::Protocol;
use super::camera;
use super::moonraker::webcams;
use crate::error::ApiError;
use crate::error::ApiResult;

#[derive(Default, Deserialize)]
pub(super) struct CameraFields {
    camera_source: Option<String>,
    camera: Option<String>,
    camera_kind: Option<String>,
    snapshot_url: Option<String>,
    #[serde(default)]
    forget_snapshot_url: bool,
    #[serde(default)]
    forget_camera: bool,
}

#[derive(Debug, PartialEq)]
pub(crate) struct CameraEdit {
    pub(super) primary: Option<Primary>,
    pub(super) kind: Option<camera::Format>,
    pub(super) snapshot: Option<Option<String>>,
    pub(super) moonraker: bool,
}

#[derive(Debug, PartialEq)]
pub(super) enum Primary {
    Custom(url::Url),
    KeepCustom,
    Select(String),
}

impl CameraFields {
    /// Only a newly submitted USB selection needs discovery. An unrelated
    /// edit must work even while the selected camera is unplugged.
    pub async fn checked_change(
        &self,
        protocol: Protocol,
        adding: bool,
        cameras: &camera::Cameras,
    ) -> ApiResult<Option<CameraEdit>> {
        let Some(value) = self
            .camera_source
            .as_deref()
            .and_then(|s| s.strip_prefix("usb:"))
        else {
            return self.change(protocol, adding);
        };
        if self.forget_camera
            || entered(self.camera.as_deref()).is_some()
            || self.camera_kind.is_some()
        {
            return Err(ApiError::Refused("usb_camera"));
        }
        let source = cameras.usb_selection(value).await?;
        Ok(Some(CameraEdit {
            primary: Some(Primary::Select(source)),
            kind: None,
            snapshot: self.snapshot()?,
            moonraker: protocol == Protocol::Moonraker,
        }))
    }

    fn change(&self, protocol: Protocol, adding: bool) -> ApiResult<Option<CameraEdit>> {
        let source = self.camera_source.as_deref();
        let moonraker = protocol == Protocol::Moonraker;
        if source.is_some() && !moonraker {
            return Err(ApiError::Refused("camera"));
        }
        let primary = if let Some(value) = entered(self.camera.as_deref()) {
            if !matches!(source, None | Some("custom")) {
                return Err(ApiError::Refused("camera"));
            }
            let url = camera::parse(value).ok_or(ApiError::Refused("camera"))?;
            Some(Primary::Custom(url))
        } else {
            self.selection(adding, moonraker)?
        };
        let kind = entered(self.camera_kind.as_deref())
            .map(camera::Format::parse)
            .transpose()?;
        let snapshot = self.snapshot()?;
        if primary.is_none() && kind.is_none() && snapshot.is_none() {
            return Ok(None);
        }
        Ok(Some(CameraEdit {
            primary,
            kind,
            snapshot,
            moonraker,
        }))
    }

    fn snapshot(&self) -> ApiResult<Option<Option<String>>> {
        let Some(value) = entered(self.snapshot_url.as_deref()) else {
            return Ok(self.forget_snapshot_url.then_some(None));
        };
        let url = camera::parse(value)
            .filter(camera::allowed_snapshot)
            .ok_or(ApiError::Refused("camera"))?;
        Ok(Some(Some(url.into())))
    }

    fn selection(&self, adding: bool, moonraker: bool) -> ApiResult<Option<Primary>> {
        let selection = match self.camera_source.as_deref() {
            Some("disabled") => "disabled",
            None | Some("custom") if self.forget_camera => "disabled",
            None if adding && moonraker => "automatic",
            None => return Ok(None),
            Some("automatic") => "automatic",
            Some("custom") if !adding => return Ok(Some(Primary::KeepCustom)),
            Some(value)
                if !adding && value.strip_prefix("uid:").is_some_and(webcams::valid_uid) =>
            {
                value
            }
            _ => return Err(ApiError::Refused("camera")),
        };
        Ok(Some(Primary::Select(selection.into())))
    }
}

/// A trimmed value, or `None` when it was left empty.
pub(super) fn entered(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

pub(super) fn required_name(name: &str) -> Result<&str, ApiError> {
    entered(Some(name)).ok_or(ApiError::Refused("name"))
}

pub(super) fn checked_location(value: Option<&str>) -> ApiResult<Option<&str>> {
    let value = entered(value);
    if value.is_some_and(|location| location.chars().count() > 80) {
        return Err(ApiError::Refused("location"));
    }
    Ok(value)
}

pub(super) fn checked_rotation(value: Option<i16>) -> ApiResult<Option<i16>> {
    match value {
        None | Some(0 | 90 | 180 | 270) => Ok(value),
        _ => Err(ApiError::Refused("camera_rotation")),
    }
}

/// When the field is present, JSON null clears it instead of leaving it unchanged.
pub(super) fn sent<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    deserializer: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
}

/// An edit's key: a new one replaces the saved one, else the saved one is kept unless forgotten.
pub(super) fn edited_token(
    entered_token: Option<&str>,
    forget: bool,
    saved: &Option<String>,
) -> Option<String> {
    match (entered(entered_token), forget) {
        (Some(token), _) => Some(token.to_string()),
        (None, true) => None,
        (None, false) => saved.clone(),
    }
}

/// An edit's serial: a new one replaces the saved one, else the saved one is kept.
pub(super) fn edited_serial(
    entered_serial: Option<&str>,
    saved: &Option<String>,
) -> Option<String> {
    entered(entered_serial).map_or_else(|| saved.clone(), |serial| Some(serial.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(value: &str) -> Option<String> {
        Some(value.to_string())
    }

    #[test]
    fn an_entered_value_is_trimmed_and_a_blank_one_is_left_out() {
        assert_eq!(entered(Some("  x ")), Some("x"));
        assert_eq!(entered(Some("   ")), None);
        assert_eq!(entered(None), None);
        assert!(required_name(" ").is_err());
        assert_eq!(required_name(" Bench ").unwrap(), "Bench");
    }

    #[test]
    fn a_location_is_at_most_80_characters_counted_as_characters() {
        assert_eq!(
            checked_location(Some(&"é".repeat(80)))
                .unwrap()
                .map(str::len),
            Some(160)
        );
        assert!(checked_location(Some(&"é".repeat(81))).is_err());
        assert_eq!(checked_location(Some(" ")).unwrap(), None);
    }

    #[test]
    fn a_location_sent_as_null_clears_it_and_one_left_out_is_unchanged() {
        #[derive(Deserialize)]
        struct Body {
            #[serde(default, deserialize_with = "sent")]
            location: Option<Option<String>>,
        }
        let parse = |json: &str| serde_json::from_str::<Body>(json).unwrap().location;
        assert_eq!(parse("{}"), None);
        assert_eq!(parse(r#"{"location": null}"#), Some(None));
        assert_eq!(parse(r#"{"location": "Shelf"}"#), Some(saved("Shelf")));
    }

    #[test]
    fn an_edited_key_is_replaced_kept_or_forgotten_and_a_new_one_wins_over_forgetting() {
        let old = saved("old");
        assert_eq!(edited_token(Some(" new "), false, &old), saved("new"));
        assert_eq!(edited_token(Some("new"), true, &old), saved("new"));
        assert_eq!(edited_token(Some(""), false, &old), old);
        assert_eq!(edited_token(None, true, &old), None);
    }

    #[test]
    fn an_edited_serial_is_replaced_or_kept() {
        let old = saved("01S");
        assert_eq!(edited_serial(Some("02S "), &old), saved("02S"));
        assert_eq!(edited_serial(Some(" "), &old), old);
        assert_eq!(edited_serial(None, &None), None);
    }

    #[test]
    fn an_edited_camera_is_replaced_kept_or_forgotten() {
        let edit = |value: Option<&str>, forget| {
            CameraFields {
                camera: value.map(str::to_owned),
                forget_camera: forget,
                ..Default::default()
            }
            .change(Protocol::Moonraker, false)
        };
        assert_eq!(edit(None, false).unwrap(), None);
        assert_eq!(
            edit(Some(" "), true).unwrap().unwrap().primary,
            Some(Primary::Select("disabled".into()))
        );
        assert!(edit(Some("not a camera"), false).is_err());
    }
}
