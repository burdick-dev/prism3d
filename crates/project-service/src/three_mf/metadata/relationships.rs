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

impl<'a> Links<'a> {
    fn add(&mut self, link: roxmltree::Node<'_, '_>, manifest: &'a Manifest) {
        match link.attribute("Type") {
            Some(MODEL_TYPE) => self.add_model(link, manifest),
            Some(THUMBNAIL_TYPE) => self.add_thumbnail(link, manifest),
            _ => {}
        }
    }

    fn add_model(&mut self, link: roxmltree::Node<'_, '_>, manifest: &'a Manifest) {
        if let Some(part) = internal_part(link, manifest)
            .filter(|part| part.path().to_ascii_lowercase().ends_with(".model"))
        {
            self.model.get_or_insert(part);
        }
    }

    fn add_thumbnail(&mut self, link: roxmltree::Node<'_, '_>, manifest: &'a Manifest) {
        if self.thumbnails.len() >= MAX_LINKED_THUMBNAILS {
            return;
        }
        if let Some(part) = internal_part(link, manifest).filter(|part| cover::eligible(part)) {
            push_new(&mut self.thumbnails, part);
        }
    }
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
        links.add(link, manifest);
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
    // Normalize literal current-directory segments, not percent-encoded ones.
    let target = target
        .strip_prefix('/')
        .unwrap_or(target)
        .split_inclusive('/')
        .filter(|segment| *segment != "./")
        .collect::<String>();
    let path = percent_decode_str(&target).decode_utf8().ok()?;
    check_path(&path).ok()?;
    find_part(manifest, &path)
}
