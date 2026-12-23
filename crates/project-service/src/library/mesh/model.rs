use std::collections::HashMap;

use super::geometry::{self, Point, Transform, Triangle, checked, number};
use super::xml::{Invalid, Parsed, Tag, Xml};

const CORE: &str = "http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
const TRIANGLES: usize = 50_000;

pub(super) fn preview(input: &str) -> Parsed<Vec<u8>> {
    let mut xml = Xml::new(input);
    let root = xml.root("model", CORE, &["xmlns", "xml:lang", "unit"])?;
    let millimeters = match root.get("unit").as_deref() {
        None | Some("millimeter") => 1.,
        Some("micron") => 0.001,
        Some("centimeter") => 10.,
        Some("inch") => 25.4,
        Some("foot") => 304.8,
        Some("meter") => 1000.,
        _ => return Err(Invalid),
    };
    loop {
        let tag = xml.child()?.ok_or(Invalid)?;
        if tag.name() == "resources" {
            tag.check("resources", &[])?;
            break;
        }
        tag.check("metadata", &["name", "preserve", "type", "xml:lang"])?;
        xml.metadata()?;
    }
    let objects = resources(&mut xml)?;
    xml.open("build")?;
    let mut remaining = TRIANGLES;
    let build = instances(&mut xml, "item", &objects, &mut remaining)?;
    xml.end()?;
    xml.finish()?;
    geometry::pack(build, millimeters)
}

type Objects = HashMap<u32, Vec<Triangle>>;

fn resources(xml: &mut Xml<'_>) -> Parsed<Objects> {
    let mut objects = Objects::new();
    let mut vertices = TRIANGLES * 3;
    let mut triangles = TRIANGLES;
    let mut components = TRIANGLES * 2;
    while let Some(tag) = xml.child()? {
        let id = new_object_id(&tag, &objects)?;
        let shape = xml.child()?.ok_or(Invalid)?;
        shape.attributes(&[])?;
        let faces = match shape.name() {
            "mesh" => mesh(xml, &mut vertices, &mut triangles)?,
            "components" => instances(xml, "component", &objects, &mut components)?,
            _ => return Err(Invalid),
        };
        xml.end()?;
        objects.insert(id, faces);
    }
    Ok(objects)
}

fn new_object_id(tag: &Tag<'_>, objects: &Objects) -> Parsed<u32> {
    tag.check(
        "object",
        &["id", "type", "name", "partnumber", "pid", "pindex"],
    )?;
    let id = object_id(tag, "id")?;
    if !matches!(tag.get("type").as_deref(), None | Some("model"))
        || objects.len() >= 4096
        || objects.contains_key(&id)
    {
        return Err(Invalid);
    }
    Ok(id)
}

fn object_id(tag: &Tag<'_>, name: &str) -> Parsed<u32> {
    let id = tag
        .required(name)?
        .parse()
        .map_err(|_parse_error| Invalid)?;
    if id == 0 {
        return Err(Invalid);
    }
    Ok(id)
}

fn mesh(xml: &mut Xml<'_>, vertices: &mut usize, triangles: &mut usize) -> Parsed<Vec<Triangle>> {
    xml.open("vertices")?;
    let mut points = Vec::new();
    while let Some(tag) = xml.child()? {
        *vertices = vertices.checked_sub(1).ok_or(Invalid)?;
        tag.check("vertex", &["x", "y", "z"])?;
        let coord = |name| number(&tag.required(name)?);
        points.push([coord("x")?, coord("y")?, coord("z")?]);
        xml.end()?;
    }
    xml.open("triangles")?;
    let mut faces = Vec::new();
    while let Some(tag) = xml.child()? {
        *triangles = triangles.checked_sub(1).ok_or(Invalid)?;
        tag.check("triangle", &["v1", "v2", "v3", "pid", "p1", "p2", "p3"])?;
        let point = |name| -> Parsed<Point> {
            let index: usize = tag
                .required(name)?
                .parse()
                .map_err(|_parse_error| Invalid)?;
            points.get(index).copied().ok_or(Invalid)
        };
        faces.push(checked([point("v1")?, point("v2")?, point("v3")?])?);
        xml.end()?;
    }
    xml.end()?;
    nonempty(faces)
}

// Core components reference earlier objects. Flatten once in document order:
// cycles and forward references fail without recursion. Every instance costs
// at least one triangle against the *shared* expansion or final build budget.
fn instances(
    xml: &mut Xml<'_>,
    name: &str,
    objects: &Objects,
    remaining: &mut usize,
) -> Parsed<Vec<Triangle>> {
    let mut faces = Vec::new();
    while let Some(tag) = xml.child()? {
        tag.check(name, &["objectid", "transform", "partnumber"])?;
        let id = object_id(&tag, "objectid")?;
        let source = objects.get(&id).ok_or(Invalid)?;
        *remaining = remaining.checked_sub(source.len()).ok_or(Invalid)?;
        let transform = Transform::read(&tag)?;
        for triangle in source {
            faces.push(transform.apply(*triangle)?);
        }
        xml.end()?;
    }
    nonempty(faces)
}

fn nonempty(faces: Vec<Triangle>) -> Parsed<Vec<Triangle>> {
    if faces.is_empty() {
        return Err(Invalid);
    }
    Ok(faces)
}
