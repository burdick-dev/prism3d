//! Resolve internal OPC package relationships to exact manifest entries.

use percent_encoding::percent_decode_str;

use super::{Manifest, Part, cover, find_part, push_new};
use crate::three_mf::check_path;

const PACKAGE_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const MODEL_TYPE: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";
const THUMBNAIL_TYPE: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail";
const MAX_LINKED_THUMBNAILS: usize = 4;

#[derive(Default)]
pub(super) struct Links<'a> {
    pub model: Option<&'a Part>,
    pub thumbnails: Vec<&'a Part>,
}

pub(super) fn read<'a>(bytes: &[u8], manifest: &'a Manifest) -> Option<Links<'a>> {
    let document = roxmltree::Document::parse(std::str::from_utf8(bytes).ok()?).ok()?;
    let root = document.root_element();
    if !root.has_tag_name((PACKAGE_NS, "Relationships")) {
        return None;
    }
    let mut links = Links::default();
    for link in root
        .children()
        .filter(|node| node.has_tag_name((PACKAGE_NS, "Relationship")))
    {
        let kind = link.attribute("Type");
        if !matches!(kind, Some(MODEL_TYPE | THUMBNAIL_TYPE)) {
            continue;
        }
        let Some(part) = internal_part(link, manifest) else {
            continue;
        };
        match kind {
            Some(MODEL_TYPE) if part.path().to_ascii_lowercase().ends_with(".model") => {
                links.model.get_or_insert(part);
            }
            Some(THUMBNAIL_TYPE)
                if links.thumbnails.len() < MAX_LINKED_THUMBNAILS && cover::eligible(part) =>
            {
                push_new(&mut links.thumbnails, part);
            }
            _ => {}
        }
    }
    Some(links)
}

fn internal_part<'a>(link: roxmltree::Node<'_, '_>, manifest: &'a Manifest) -> Option<&'a Part> {
    if !matches!(link.attribute("TargetMode"), None | Some("Internal")) {
        return None;
    }
    let target = link.attribute("Target")?;
    if target.contains(['?', '#']) || target.starts_with("//") {
        return None;
    }
    let path = percent_decode_str(target.trim_start_matches('/'))
        .decode_utf8()
        .ok()?;
    check_path(&path).ok()?;
    find_part(manifest, &path)
}
