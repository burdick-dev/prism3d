//! What a person enters when adding or editing a printer: trimmed, checked, and for an edit,
//! whether the saved value is kept, replaced, or forgotten.

use serde::Deserialize;

use super::camera;
use crate::error::ApiError;
use crate::error::ApiResult;

/// `None` keeps the saved camera; `Some(None)` forgets it.
pub(super) fn edit_camera(
    value: Option<&str>,
    forget: bool,
) -> ApiResult<Option<Option<url::Url>>> {
    match (entered(value), forget) {
        (Some(entered), _) => Ok(Some(Some(
            camera::parse(entered).ok_or(ApiError::Refused("camera"))?,
        ))),
        (None, true) => Ok(Some(None)),
        (None, false) => Ok(None),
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

/// When the field is present, JSON null clears it instead of leaving it unchanged.
pub(super) fn sent_location<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error> {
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
            #[serde(default, deserialize_with = "sent_location")]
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
        assert_eq!(edit_camera(None, false).unwrap(), None);
        assert_eq!(edit_camera(Some(" "), true).unwrap(), Some(None));
        assert!(edit_camera(Some("not a camera"), false).is_err());
    }
}
