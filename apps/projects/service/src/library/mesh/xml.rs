//! Pull parser for a fixed-depth grammar. Do not build a tree, load DTDs,
//! resolve custom entities, or skip arbitrary extension subtrees.

use std::borrow::Cow;

use quick_xml::events::{BytesDecl, BytesStart, Event};
use quick_xml::{Reader, XmlVersion, escape::resolve_xml_entity};

const PACKAGE_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const MODEL_TYPE: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";

#[derive(Debug)]
pub(super) struct Invalid;
pub(super) type Parsed<T> = Result<T, Invalid>;

pub(super) fn check_links(input: &str, path: &str) -> Parsed<()> {
    let mut xml = Xml::new(input);
    xml.root("Relationships", PACKAGE_NS, &["xmlns"])?;
    let mut models = 0;
    while let Some(link) = xml.child()? {
        link.check("Relationship", &["Id", "Type", "Target", "TargetMode"])?;
        let target = link.internal_target()?;
        if link.required("Type")? == MODEL_TYPE {
            check_model_path(&target, path)?;
            models += 1;
        }
        xml.end()?;
    }
    if models != 1 {
        return Err(Invalid);
    }
    xml.finish()
}

fn check_model_path(target: &str, path: &str) -> Parsed<()> {
    let relative = target.strip_prefix('/').unwrap_or(target);
    path.eq_ignore_ascii_case(relative)
        .then_some(())
        .ok_or(Invalid)
}

pub(super) struct Tag<'a>(BytesStart<'a>);

impl Tag<'_> {
    fn internal_target(&self) -> Parsed<Cow<'_, str>> {
        let target = self.required("Target")?;
        if !matches!(self.get("TargetMode").as_deref(), None | Some("Internal"))
            || target.contains([':', '\\', '?', '#', '%'])
            || target.starts_with("//")
        {
            return Err(Invalid);
        }
        Ok(target)
    }

    pub(super) fn name(&self) -> &str {
        self.0.name().0
    }

    pub(super) fn check(&self, name: &str, fields: &[&str]) -> Parsed<()> {
        if self.name() != name {
            return Err(Invalid);
        }
        self.attributes(fields)
    }

    pub(super) fn attributes(&self, fields: &[&str]) -> Parsed<()> {
        if self.0.len() > 4096 {
            return Err(Invalid);
        }
        // quick-xml checks for duplicate attributes by scanning earlier ones.
        // Cap the list before doing any attribute lookups.
        for (index, attr) in self.0.attributes().enumerate() {
            let attr = attr.map_err(|_xml_error| Invalid)?;
            if index >= 16 {
                return Err(Invalid);
            }
            check_attribute(attr.key.0, &attr.value, fields)?;
            attr.normalized_value(XmlVersion::Implicit1_0)
                .map_err(|_xml_error| Invalid)?;
        }
        Ok(())
    }

    pub(super) fn get(&self, key: &str) -> Option<Cow<'_, str>> {
        self.0
            .try_get_attribute(key)
            .ok()??
            .normalized_value(XmlVersion::Implicit1_0)
            .ok()
    }

    pub(super) fn required(&self, key: &str) -> Parsed<Cow<'_, str>> {
        self.get(key).ok_or(Invalid)
    }
}

// A producer may declare unused prefixes. Never interpret prefixed
// elements or attributes (in particular, a production part path).
fn check_attribute(key: &str, value: &str, fields: &[&str]) -> Parsed<()> {
    let known = key.starts_with("xmlns:") || fields.contains(&key);
    if !known || value.contains('<') {
        return Err(Invalid);
    }
    Ok(())
}

fn check_declaration(decl: &BytesDecl<'_>) -> Parsed<()> {
    if decl.len() > 256 || decl.version().map_err(|_xml_error| Invalid)? != "1.0" {
        return Err(Invalid);
    }
    let encoding = decl.encoding().transpose().map_err(|_xml_error| Invalid)?;
    if encoding.is_some_and(|value| !value.eq_ignore_ascii_case("utf-8")) {
        return Err(Invalid);
    }
    Ok(())
}

pub(super) struct Xml<'a> {
    reader: Reader<&'a [u8]>,
    remaining: usize,
}

impl<'a> Xml<'a> {
    pub(super) fn new(input: &'a str) -> Self {
        let mut reader = Reader::from_str(input);
        reader.config_mut().expand_empty_elements = true;
        reader.config_mut().check_comments = true;
        Self {
            reader,
            remaining: 800_000,
        }
    }

    fn next(&mut self) -> Parsed<Event<'a>> {
        loop {
            self.remaining = self.remaining.checked_sub(1).ok_or(Invalid)?;
            match self.reader.read_event().map_err(|_xml_error| Invalid)? {
                Event::Comment(_) => {}
                Event::Text(text) if text.trim().is_empty() => {}
                event => return Ok(event),
            }
        }
    }

    pub(super) fn root(&mut self, name: &str, namespace: &str, fields: &[&str]) -> Parsed<Tag<'a>> {
        let mut event = self.next()?;
        if let Event::Decl(decl) = event {
            check_declaration(&decl)?;
            event = self.next()?;
        }
        let Event::Start(start) = event else {
            return Err(Invalid);
        };
        let root = Tag(start);
        root.check(name, fields)?;
        if root.get("xmlns").is_some_and(|value| value != namespace) {
            return Err(Invalid);
        }
        Ok(root)
    }

    // With empty elements expanded, every start has one matching end.
    pub(super) fn child(&mut self) -> Parsed<Option<Tag<'a>>> {
        match self.next()? {
            Event::Start(tag) => Ok(Some(Tag(tag))),
            Event::End(_) => Ok(None),
            _ => Err(Invalid),
        }
    }

    pub(super) fn open(&mut self, name: &str) -> Parsed<()> {
        self.child()?.ok_or(Invalid)?.check(name, &[])
    }

    pub(super) fn end(&mut self) -> Parsed<()> {
        self.child()?.is_none().then_some(()).ok_or(Invalid)
    }

    pub(super) fn metadata(&mut self) -> Parsed<()> {
        loop {
            match self.next()? {
                Event::Text(_) | Event::CData(_) => {}
                Event::GeneralRef(r)
                    if resolve_xml_entity(&r).is_some()
                        || r.resolve_char_ref()
                            .map_err(|_xml_error| Invalid)?
                            .is_some() => {}
                Event::End(_) => return Ok(()),
                _ => return Err(Invalid),
            }
        }
    }

    pub(super) fn finish(mut self) -> Parsed<()> {
        matches!(self.next()?, Event::Eof)
            .then_some(())
            .ok_or(Invalid)
    }
}
