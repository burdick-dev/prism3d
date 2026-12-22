use std::collections::{HashMap, HashSet, hash_map::Entry};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::library::storage::portable_character;

#[derive(Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct SupportFolders {
    documents: String,
    images: String,
    extras: String,
}

impl Default for SupportFolders {
    fn default() -> Self {
        Self {
            documents: "Documents".into(),
            images: "Images".into(),
            extras: "Extras".into(),
        }
    }
}

impl SupportFolders {
    pub(crate) fn parse(raw: &str) -> Result<Self, String> {
        const INVALID: &str = "PROJECT_SUPPORT_FOLDERS must give distinct, safe folder names for documents, images or extras";
        let value: Self = serde_json::from_str(raw).map_err(|_parse_error| INVALID)?;
        let mut names = HashSet::from([
            "models".into(),
            "plates".into(),
            "sliced".into(),
            "project.json".into(),
        ]);
        for name in [&value.documents, &value.images, &value.extras] {
            if name.is_empty() || clean(name, 80) != *name || !names.insert(name.to_lowercase()) {
                return Err(INVALID.into());
            }
        }
        Ok(value)
    }

    pub(in crate::library) fn folder<'a>(&'a self, kind: &str, model: Option<&'a str>) -> &'a str {
        match kind {
            "print" => "Plates",
            "sliced" => "Sliced",
            "source" | "exchange" | "mesh" => model.unwrap_or("Models"),
            "document" => &self.documents,
            "image" => &self.images,
            _ => &self.extras,
        }
    }
}

// Keep paths portable across NAS clients. A tilde is reserved for generated
// revision and collision suffixes. The manifest always keeps the actual name.
fn clean(value: &str, limit: usize) -> String {
    let mut name = String::new();
    for ch in value.chars() {
        let safe = ch != '~' && portable_character(ch);
        if name.len() + ch.len_utf8() > limit {
            break;
        }
        name.push(if safe { ch } else { '_' });
    }
    let name = name.trim_matches([' ', '.']);
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if stem.is_empty() {
        return "_".into();
    }
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || matches!(
            stem.as_bytes(),
            [b'C', b'O', b'M', b'0'..=b'9'] | [b'L', b'P', b'T', b'0'..=b'9']
        )
    {
        return format!("_{name}");
    }
    name.to_owned()
}

pub(super) fn directory(title: &str, project: Uuid) -> String {
    let tag = hex::encode(&project.as_bytes()[..6]);
    format!("Projects/{} [{tag}]", clean(title, 100))
}

#[derive(Default)]
pub(in crate::library) struct Paths(HashMap<String, Option<Uuid>>);

impl Paths {
    pub(super) fn previous(paths: Vec<(String, Uuid)>) -> Self {
        Self(
            paths
                .into_iter()
                .map(|(path, id)| (path.to_lowercase(), Some(id)))
                .collect(),
        )
    }

    pub(in crate::library) fn model(&mut self, name: &str) -> String {
        self.allocate("Models", &clean(name, 108), "", None)
    }

    pub(super) fn prefer(&mut self, path: &str, id: Uuid) -> bool {
        *self.0.entry(path.to_lowercase()).or_insert(Some(id)) == Some(id)
    }

    pub(in crate::library) fn file(
        &mut self,
        folder: &str,
        name: &str,
        revision: i32,
        id: Uuid,
    ) -> String {
        let (stem, extension) = match name.rsplit_once('.') {
            Some((stem, ext)) if !ext.is_empty() => (stem, format!(".{}", clean(ext, 32))),
            _ => (name, String::new()),
        };
        let mut stem = clean(stem, 134);
        if revision > 1 {
            stem.push_str(&format!("~r{revision}"));
        }
        self.allocate(folder, &stem, &extension, Some(id))
    }

    fn allocate(&mut self, folder: &str, stem: &str, extension: &str, id: Option<Uuid>) -> String {
        let mut path = format!("{folder}/{stem}{extension}");
        let mut number = 1;
        loop {
            match self.0.entry(path.to_lowercase()) {
                Entry::Vacant(slot) => {
                    slot.insert(id);
                    return path;
                }
                Entry::Occupied(slot) if id.is_some() && *slot.get() == id => return path,
                _ => (),
            }
            number += 1;
            path = format!("{folder}/{stem}~{number}{extension}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_cannot_escape_or_alias_other_files() {
        let mut paths = Paths::default();
        assert_eq!(paths.model("../../Axle"), "Models/_.._Axle");
        assert_eq!(paths.model("CON"), "Models/_CON");
        let mut file = |name: &str, revision| paths.file("Models", name, revision, Uuid::new_v4());
        assert_eq!(file("NUL.step", 1), "Models/_NUL.step");
        assert_eq!(file("Clip.step", 1), "Models/Clip.step");
        assert_eq!(file("CLIP.STEP", 1), "Models/CLIP~2.STEP");
        assert_eq!(file("Clip.step", 2), "Models/Clip~r2.step");
        let long = file(&format!("{}.FCStd", "軸".repeat(80)), 10);
        // The 134-byte stem limit keeps 44 of the three-byte characters.
        assert_eq!(long, format!("Models/{}~r10.FCStd", "軸".repeat(44)));
    }
}
