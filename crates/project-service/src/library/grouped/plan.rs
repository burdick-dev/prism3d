use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{ApiError, StagedFile};
pub(super) use crate::library::bundle::MAX_FILES;
use crate::library::rights::{self, Claims, Permission};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Plan {
    pub import_id: Uuid,
    pub location_id: Uuid,
    storage_basis: Basis,
    pub destination: Destination,
    pub entries: Vec<Entry>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Basis {
    OwnDesign,
    Reviewed,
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
    pub permission: Option<Permission>,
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

    fn validate_source(&self) -> Result<(), ApiError> {
        if self.inbox.is_some() && self.member.is_some() {
            return Err(ApiError::invalid(
                "Choose either an Inbox file or a ZIP member.",
            ));
        }
        Ok(())
    }

    fn validate_credit(&self, basis: &Basis) -> Result<(), ApiError> {
        match (basis, &self.permission) {
            (Basis::OwnDesign, None) if self.attribution.is_none() && self.inbox.is_none() => {
                Ok(())
            }
            (Basis::Reviewed, Some(permission)) => {
                permission.validate()?;
                if let Some(claims) = &self.attribution {
                    claims.validate()?;
                }
                Ok(())
            }
            _ => Err(rights::unresolved()),
        }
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
        let mut plan: Self = serde_json::from_slice(bytes).map_err(|_| {
            ApiError::invalid("Check the import plan, credit and permission fields.")
        })?;
        if !(1..=MAX_FILES).contains(&plan.entries.len()) {
            return Err(ApiError::invalid("Choose between 1 and 32 files."));
        }
        let mut ids = BTreeSet::new();
        for entry in &plan.entries {
            if !ids.insert(entry.id) {
                return Err(ApiError::invalid("Give each entry a distinct ID."));
            }
            entry.validate_source()?;
            plan.destination.check(entry)?;
            entry.validate_credit(&plan.storage_basis)?;
        }
        plan.destination.validate_initial(&ids)?;
        Ok(plan)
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
