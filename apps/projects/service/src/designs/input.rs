use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

use super::ApiError;
use crate::library::credential_free_http_url;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Page {
    pub after: Option<Uuid>,
    pub revision: Option<Uuid>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Create {
    pub request_id: Uuid,
    pub details: Details,
    pub target: Option<Target>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Update {
    pub revision: Uuid,
    pub change: Change,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Change {
    Edit {
        id: Uuid,
        details: Map<String, Value>,
    },
    Link {
        id: Uuid,
        // Only explicit null detaches the current Library reference.
        #[serde(deserialize_with = "Deserialize::deserialize")]
        target: Option<Target>,
    },
    Move {
        id: Uuid,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        before: Option<Uuid>,
    },
    SetAside {
        id: Uuid,
    },
    Resume {
        id: Uuid,
    },
    Complete {
        id: Uuid,
    },
    Reopen {
        id: Uuid,
    },
    Remove {
        id: Uuid,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Target {
    pub project_id: Uuid,
    pub model_id: Option<Uuid>,
    pub revision_id: Option<Uuid>,
    pub snapshot_id: Option<Uuid>,
}

impl Target {
    pub fn validate(&self) -> Result<(), ApiError> {
        let links = [self.model_id, self.revision_id, self.snapshot_id];
        if links.iter().flatten().count() > 1 {
            return Err(ApiError::invalid("Choose one model, revision or snapshot."));
        }
        Ok(())
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Priority {
    Low,
    #[default]
    Normal,
    High,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Stage {
    #[default]
    Idea,
    Design,
    Preparing,
    Testing,
    Ready,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Details {
    title: String,
    notes: Option<String>,
    source_url: Option<String>,
    printer_type: Option<String>,
    material: Option<String>,
    #[serde(default)]
    priority: Priority,
    #[serde(default)]
    stage: Stage,
}

impl Details {
    // Omission leaves a field untouched; null deliberately clears an optional
    // value. Validate the combined record with the same rules as creation.
    pub fn edited(
        mut current: Map<String, Value>,
        changes: Map<String, Value>,
    ) -> Result<Self, ApiError> {
        current.extend(changes);
        let mut details: Self = serde_json::from_value(Value::Object(current))
            .map_err(|_invalid_details| ApiError::invalid("Invalid design details."))?;
        details.validate()?;
        Ok(details)
    }

    pub fn validate(&mut self) -> Result<(), ApiError> {
        self.title = self.title.trim().to_owned();
        if self.title.is_empty() || !label(&self.title, 200) {
            return Err(ApiError::invalid(
                "Use a design title of 1 to 200 characters.",
            ));
        }
        self.notes = optional(&self.notes, notes)?;
        self.source_url = optional(&self.source_url, source_url)?;
        self.printer_type = optional(&self.printer_type, preference)?;
        self.material = optional(&self.material, preference)?;
        Ok(())
    }
}

fn optional(
    field: &Option<String>,
    check: fn(&str) -> Result<(), ApiError>,
) -> Result<Option<String>, ApiError> {
    let Some(text) = field.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    check(text)?;
    Ok(Some(text.to_owned()))
}

fn notes(text: &str) -> Result<(), ApiError> {
    if text.chars().count() > 4000 || text.contains('\0') {
        return Err(ApiError::invalid(
            "Use up to 4000 characters for design notes.",
        ));
    }
    Ok(())
}

fn source_url(url: &str) -> Result<(), ApiError> {
    if url.len() > crate::MAX_IMPORT_TEXT_BYTES || credential_free_http_url(url).is_none() {
        return Err(ApiError::invalid(
            "Use an HTTP or HTTPS link without credentials.",
        ));
    }
    Ok(())
}

fn preference(text: &str) -> Result<(), ApiError> {
    if !label(text, 120) {
        return Err(ApiError::invalid(
            "Use up to 120 characters per preference.",
        ));
    }
    Ok(())
}

fn label(value: &str, limit: usize) -> bool {
    value.chars().count() <= limit && !value.chars().any(char::is_control)
}
