//! Stream only model-level metadata, which precedes resources and build data.

use std::io::BufRead;

use quick_xml::{
    NsReader, XmlVersion,
    escape::resolve_xml_entity,
    events::{BytesRef, BytesStart, Event},
    name::ResolveResult,
};

use super::Metadata;
use crate::description;

const CORE_NS: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
const LABEL_BYTES: usize = 2 * 1024;
const DESCRIPTION_BYTES: usize = 32 * 1024;

pub(super) fn read(input: impl BufRead) -> Option<Metadata> {
    let mut reader = NsReader::from_reader(input);
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let (namespace, event) = reader.read_resolved_event_into(&mut buffer).ok()?;
        match event {
            Event::Start(tag) if model_tag(&namespace, &tag, "model") => break,
            Event::Empty(tag) if model_tag(&namespace, &tag, "model") => {
                return Some(Metadata::default());
            }
            Event::Text(text) if text.trim().is_empty() => {}
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) => {}
            _ => return None, // In particular, do not process a DTD.
        }
    }

    let mut metadata = Metadata::default();
    read_header(&mut reader, &mut metadata);
    Some(metadata)
}

fn model_tag(namespace: &ResolveResult<'_>, tag: &BytesStart<'_>, local: &str) -> bool {
    let core = match namespace {
        ResolveResult::Bound(namespace) => namespace.as_ref() == CORE_NS,
        ResolveResult::Unbound => true, // Some producers omit the core namespace.
        ResolveResult::Unknown(_) => false,
    };
    core && tag.local_name().as_ref() == local
}

fn read_header(reader: &mut NsReader<impl BufRead>, metadata: &mut Metadata) {
    let mut buffer = Vec::new();
    let mut scratch = Vec::new();
    loop {
        buffer.clear();
        let Ok((namespace, event)) = reader.read_resolved_event_into(&mut buffer) else {
            break;
        };
        match event {
            Event::Start(tag) if model_tag(&namespace, &tag, "metadata") => {
                let field = field_name(&tag);
                let Ok(value) = read_value(reader, &tag, field, &mut scratch) else {
                    break;
                };
                if let Some((field, text)) = field.zip(value) {
                    field.set(metadata, &text);
                }
            }
            Event::Empty(tag) if model_tag(&namespace, &tag, "metadata") => {}
            Event::Text(text) if text.trim().is_empty() => {}
            Event::Comment(_) | Event::PI(_) => {}
            _ => break,
        }
    }
}

#[derive(Clone, Copy)]
enum Field {
    Title,
    Designer,
    Creator,
    License,
    Description,
    ProfileTitle,
    ProfileAuthor,
}

impl Field {
    fn set(self, metadata: &mut Metadata, raw: &str) {
        let value = self.normalize(raw);
        if value.is_empty() {
            return;
        }
        let dest = self.destination(metadata);
        if matches!(self, Self::Designer) {
            *dest = Some(value);
        } else {
            dest.get_or_insert(value);
        }
    }

    fn normalize(self, raw: &str) -> String {
        match self {
            Self::Description => description::slicer_text(raw),
            _ => raw.split_whitespace().collect::<Vec<_>>().join(" "),
        }
    }

    fn destination(self, metadata: &mut Metadata) -> &mut Option<String> {
        match self {
            Self::Title => &mut metadata.title,
            Self::Designer | Self::Creator => &mut metadata.creator,
            Self::License => &mut metadata.license,
            Self::Description => &mut metadata.description,
            Self::ProfileTitle => &mut metadata.profile_title,
            Self::ProfileAuthor => &mut metadata.profile_author,
        }
    }

    fn limit(self) -> usize {
        match self {
            Self::Description => DESCRIPTION_BYTES,
            _ => LABEL_BYTES,
        }
    }
}

fn field_name(tag: &BytesStart<'_>) -> Option<Field> {
    let name = tag.try_get_attribute("name").ok()??;
    Some(
        match name
            .normalized_value(XmlVersion::Implicit1_0)
            .ok()?
            .as_ref()
        {
            "Title" => Field::Title,
            "Designer" => Field::Designer,
            "Creator" | "Author" => Field::Creator,
            "License" | "LicenseTerms" => Field::License,
            "Description" => Field::Description,
            "ProfileTitle" => Field::ProfileTitle,
            "ProfileAuthor" => Field::ProfileAuthor,
            _ => return None,
        },
    )
}

fn read_value(
    reader: &mut NsReader<impl BufRead>,
    tag: &BytesStart<'_>,
    field: Option<Field>,
    scratch: &mut Vec<u8>,
) -> quick_xml::Result<Option<String>> {
    let Some(field) = field else {
        reader.read_to_end_into(tag.name(), scratch)?;
        return Ok(None);
    };
    let limit = field.limit();
    let mut output = Some(String::new());
    loop {
        scratch.clear();
        match reader.read_event_into(scratch)? {
            Event::Text(text) => append(&mut output, &text.xml10_content(), limit),
            Event::CData(text) => append(&mut output, &text.xml10_content(), limit),
            Event::GeneralRef(reference) => append_reference(&mut output, &reference, limit),
            Event::Comment(_) | Event::PI(_) => {}
            Event::Start(child) => {
                reader.read_to_end_into(child.name(), &mut Vec::new())?;
                output = None;
            }
            Event::Empty(_) => output = None,
            Event::End(_) => return Ok(output),
            _ => return Ok(None),
        }
    }
}

fn append_reference(output: &mut Option<String>, reference: &BytesRef<'_>, limit: usize) {
    match reference.resolve_char_ref() {
        Ok(Some(ch)) => append(output, ch.encode_utf8(&mut [0; 4]), limit),
        Ok(None) => match resolve_xml_entity(reference) {
            Some(text) => append(output, text, limit),
            None => *output = None,
        },
        Err(_) => *output = None,
    }
}

fn append(output: &mut Option<String>, text: &str, limit: usize) {
    if let Some(output_text) = output {
        if output_text.len() + text.len() > limit {
            *output = None;
        } else {
            output_text.extend(
                text.chars()
                    .filter(|&ch| !ch.is_control() || ch.is_whitespace()),
            );
        }
    }
}
