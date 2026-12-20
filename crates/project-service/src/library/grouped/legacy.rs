//! Wire compatibility only. Old v1 receipt hashes include these fields in
//! declaration order (including omitted uses serialized as null). Never
//! persist the declaration or consult it to decide whether an action is allowed.
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Permission {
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
