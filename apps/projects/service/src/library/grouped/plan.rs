use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{ApiError, StagedFile};
pub(super) use crate::library::bundle::MAX_FILES;
use crate::library::{credit::Claims, presentation::Discovery};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    pub import_id: Uuid,
    pub location_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    storage_basis: Option<Basis>,
    pub destination: Destination,
    pub entries: Vec<Entry>,
    // Absent on existing v1 receipts. Search context is never file credit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discovery: Option<Discovery>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Basis {
    OwnDesign,
    Reviewed,
}

// Old v1 receipt hashes include these fields in declaration order, including
// omitted uses serialized as null. Neither grouped intake nor a revision
// start treats this retired declaration as evidence or authorization.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LegacyPermission {
    basis: String,
    evidence: Option<Evidence>,
    uses: Uses,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Evidence {
    granted_by: String,
    reference: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Uses {
    managed_storage: Option<String>,
    editable_copy: Option<String>,
    zip_export: Option<String>,
    restore: Option<String>,
    remix: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Destination {
    New {
        initial_entry_id: Uuid,
        title: Option<String>,
    },
    Existing {
        project_id: Uuid,
        location_revision: Uuid,
        generation: i64,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct InboxSelection {
    pub name: String,
    pub file_name: String,
    pub version: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    pub id: Uuid,
    pub member: Option<String>,
    pub target: Target,
    // Keep the canonical v1 serialization of previously committed requests.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attribution: Option<Claims>,
    #[serde(skip_serializing_if = "Option::is_none")]
    permission: Option<LegacyPermission>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inbox: Option<InboxSelection>,
}

impl Entry {
    pub fn method(&self) -> &'static str {
        if self.inbox.is_some() {
            "inbox"
        } else if self.member.is_some() {
            "zip"
        } else {
            "device"
        }
    }

    fn validate(&self, destination: &Destination) -> Result<(), ApiError> {
        if self.inbox.is_some() && self.member.is_some() {
            return Err(ApiError::invalid(
                "Choose either an Inbox file or a ZIP member.",
            ));
        }
        destination.check(self)?;
        if let Some(claims) = &self.attribution {
            claims.validate()?;
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Target {
    InitialModel {},
    Project {},
    Model { model_id: Uuid },
    Revision { parent_revision_id: Uuid },
}

impl Plan {
    pub fn origin(&self) -> super::intake::Mode {
        match self.storage_basis {
            Some(Basis::OwnDesign) => super::intake::Mode::OwnDesign,
            _ => super::intake::Mode::Attributed,
        }
    }

    pub fn initial_file<'a>(&self, files: &'a [StagedFile]) -> Option<&'a StagedFile> {
        let Destination::New {
            initial_entry_id, ..
        } = self.destination
        else {
            return None;
        };
        self.entries
            .iter()
            .zip(files)
            .find_map(|(e, file)| (e.id == initial_entry_id).then_some(file))
    }

    pub fn read(bytes: &[u8]) -> Result<Self, ApiError> {
        let mut plan: Self = serde_json::from_slice(bytes).map_err(|_parse_error| {
            ApiError::invalid("Check the import plan and attribution fields.")
        })?;
        let ids = plan.validate_entries()?;
        plan.destination.validate_initial(&ids)?;
        if let Some(details) = plan.discovery.take() {
            plan.check_listing(&details)?;
            plan.discovery = details.normalized();
        }
        Ok(plan)
    }

    fn validate_entries(&self) -> Result<BTreeSet<Uuid>, ApiError> {
        if !(1..=MAX_FILES).contains(&self.entries.len()) {
            return Err(ApiError::invalid("Choose between 1 and 32 files."));
        }
        let mut ids = BTreeSet::new();
        for entry in &self.entries {
            if !ids.insert(entry.id) {
                return Err(ApiError::invalid("Give each entry a distinct ID."));
            }
            entry.validate(&self.destination)?;
        }
        Ok(ids)
    }

    fn check_listing(&self, details: &Discovery) -> Result<(), ApiError> {
        let missing =
            || ApiError::invalid("Discover details require an initial file with a listing.");
        let Destination::New {
            initial_entry_id, ..
        } = self.destination
        else {
            return Err(missing());
        };
        self.entries
            .iter()
            .find(|entry| entry.id == initial_entry_id)
            .and_then(|entry| entry.attribution.as_ref())
            .and_then(|claims| claims.source_url.as_ref())
            .ok_or_else(missing)?;
        for field in [&details.title, &details.snippet, &details.thumbnail_url]
            .into_iter()
            .flatten()
        {
            if field.len() > crate::MAX_IMPORT_TEXT_BYTES || field.contains('\0') {
                return Err(ApiError::invalid(
                    "Check the Discover details for this listing.",
                ));
            }
        }
        Ok(())
    }
}

pub(super) fn valid_title(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 160 || name.contains('\0') {
        return Err(ApiError::invalid("Choose a title of 1 to 160 characters."));
    }
    Ok(name.to_owned())
}

impl Destination {
    fn validate_initial(&mut self, ids: &BTreeSet<Uuid>) -> Result<(), ApiError> {
        let Self::New {
            initial_entry_id,
            title,
        } = self
        else {
            return Ok(());
        };
        if !ids.contains(initial_entry_id) {
            return Err(ApiError::invalid("Choose the initial file."));
        }
        if let Some(name) = title {
            *name = valid_title(name)?;
        }
        Ok(())
    }

    fn check(&self, entry: &Entry) -> Result<(), ApiError> {
        match (self, entry.target) {
            (Self::New { .. }, Target::InitialModel {}) => Ok(()),
            (
                Self::New {
                    initial_entry_id, ..
                },
                Target::Project {},
            ) if *initial_entry_id != entry.id => Ok(()),
            (
                Self::Existing { .. },
                Target::Project {} | Target::Model { .. } | Target::Revision { .. },
            ) => Ok(()),
            _ => Err(ApiError::invalid(
                "Choose a file action for this destination.",
            )),
        }
    }
}
