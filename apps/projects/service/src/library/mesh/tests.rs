use super::model::preview;
use super::xml::Invalid;

const MESH: &str = r#"<object id="1"><mesh>
<vertices><vertex x="0" y="0" z="0"/><vertex x="1" y="0" z="0"/><vertex x="0" y="1" z="0"/></vertices>
<triangles><triangle v1="0" v2="1" v3="2"/></triangles>
</mesh></object>"#;
const ITEM: &str = r#"<item objectid="1"/>"#;

fn model(objects: &str, build: &str) -> String {
    format!("<model><resources>{objects}</resources><build>{build}</build></model>")
}

fn positions(document: &str) -> Vec<f32> {
    let bytes = preview(document).unwrap();
    let (values, tail) = bytes.as_chunks::<4>();
    assert!(tail.is_empty());
    values.iter().copied().map(f32::from_le_bytes).collect()
}

#[test]
fn build_instances_compose_component_then_item_transforms_in_document_units() {
    let assembly = r#"<object id="3"><components>
      <component objectid="1" transform="1 0 0 0 1 0 0 0 1 1 2 0"/>
    </components></object>"#;
    let unused = MESH.replace("id=\"1\"", "id=\"2\"");
    let items = r#"<item objectid="3" transform="0 1 0 -1 0 0 0 0 1 3 0 4"/><item objectid="1"/>"#;
    let document = model(&format!("{MESH}{unused}{assembly}"), items)
        .replace("<model>", "<model unit=\"centimeter\">");
    assert_eq!(
        positions(&document),
        [
            10., 10., 40., 10., 20., 40., 0., 10., 40., 0., 0., 0., 10., 0., 0., 0., 10., 0.,
        ]
    );
}

#[test]
fn convert_core_units_to_millimeters() {
    for (unit, mm) in [
        ("micron", 0.001),
        ("millimeter", 1.),
        ("centimeter", 10.),
        ("inch", 25.4),
        ("foot", 304.8),
        ("meter", 1000.),
    ] {
        let root = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
            <model unit="{unit}" xml:lang="en-US" xmlns:m="urn:unused"><!-- test -->"#
        );
        let input = model(MESH, ITEM).replace("<model>", &root);
        assert_eq!(positions(&input), [0., 0., 0., mm, 0., 0., 0., mm, 0.]);
    }
}

#[test]
fn missing_ambiguous_or_unsupported_geometry_never_produces_a_partial_preview() {
    let valid = model(MESH, ITEM);
    let cycle = r#"<object id="2"><components><component objectid="2"/></components></object>"#;
    for invalid in [
        model(MESH, ""),
        model(&format!("{MESH}{MESH}"), ITEM),
        model(&format!("{MESH}{cycle}"), "<item objectid=\"2\"/>"),
        model(MESH, &format!("{ITEM}<item objectid=\"5\"/>")),
        model(
            MESH,
            r#"<item objectid="1" p:path="https://example.test/a.model"/>"#,
        ),
        valid.replace("<model>", "<model unit=\"yard\">"),
        valid.replace("<model>", "<model requiredextensions=\"p\">"),
        valid.replace("<model>", "<model xmlns=\"foreign\">"),
        valid.replace("<mesh>", "<mesh xmlns=\"foreign\">"),
        valid.replace("<mesh>", "<other/>"),
        valid.replace("id=\"1\"", "id=\"0\""),
        valid.replace("v3=\"2\"", "v3=\"3\""),
        valid.replace("v3=\"2\"", "v3=\"1\""),
        valid.replace("y=\"1\"", "y=\"NaN\""),
        valid.replace("y=\"1\"", "y=\"1e99\""),
        valid.replace("y=\"1\"", "y=\"2000000\""),
        valid.replace("y=\"1\"", "y=\"1e-70\""),
        valid.replace("y=\"1\"", &format!("y=\"{}1\"", "0".repeat(64))),
        valid.replace("</build>", "</build><build/>"),
        valid.replace("</vertices>", ""),
        valid.replace("<build>", "<build>text"),
        valid.replace("<resources>", "<metadata><script/></metadata><resources>"),
        format!(r#"<?xml version="1.1"?>{valid}"#),
        format!(r#"<?xml version="1.0" encoding="ascii"?>{valid}"#),
        format!("<!DOCTYPE model [<!ENTITY x SYSTEM 'file:///nothing'>]>{valid}"),
        format!("{valid}<model/>"),
    ] {
        assert!(preview(&invalid).is_err(), "{invalid}");
    }
}

#[test]
fn reject_invalid_transforms_instead_of_drawing_the_untransformed_object() {
    for transform in [
        "1 2 3",
        "1 0 0 0 1 0 0 0 1 inf 0 0",
        "1 0 0 0 1 0 0 0 0 0 0 0",
        "1 0 0 0 1 0 0 0 1 0 0 0 1",
    ] {
        let item = format!(r#"<item objectid="1" transform="{transform}"/>"#);
        assert!(preview(&model(MESH, &item)).is_err(), "{transform}");
    }
}

#[test]
fn repeated_components_cannot_multiply_work_even_outside_the_build() {
    let mut objects = MESH.to_owned();
    for id in 2..=20 {
        let child = format!(r#"<component objectid="{}"/>"#, id - 1);
        objects.push_str(&format!(
            r#"<object id="{id}"><components>{child}{child}</components></object>"#
        ));
    }
    assert!(preview(&model(&objects, ITEM)).is_err());
}

#[test]
fn an_object_id_or_vertex_index_that_is_not_a_whole_number_is_refused() {
    let valid = model(MESH, ITEM);
    for (number, replacement) in [
        ("id=\"1\"", "id=\"one\""),
        ("id=\"1\"", "id=\"-1\""),
        ("v3=\"2\"", "v3=\"two\""),
        ("v3=\"2\"", "v3=\"2.0\""),
    ] {
        let invalid = valid.replace(number, replacement);
        assert!(matches!(preview(&invalid), Err(Invalid)), "{replacement}");
    }
}

#[test]
fn an_attribute_with_an_undefined_entity_is_refused_even_when_nothing_reads_it() {
    let named = MESH.replace("id=\"1\"", "id=\"1\" name=\"Bracket &amp; clip\"");
    assert_eq!(positions(&model(&named, ITEM)).len(), 9);
    let undefined = named.replace("&amp;", "&custom;");
    assert!(matches!(preview(&model(&undefined, ITEM)), Err(Invalid)));
}

#[test]
fn metadata_text_may_use_character_references_but_not_custom_or_malformed_ones() {
    let with_title = |text: &str| {
        let title = format!("<metadata name=\"Title\">{text}</metadata><resources>");
        model(MESH, ITEM).replace("<resources>", &title)
    };
    for text in [
        "Bracket &amp; clip",
        "Bracket &#38; clip",
        "Bracket &#x26; clip",
    ] {
        assert_eq!(positions(&with_title(text)).len(), 9, "{text}");
    }
    for text in ["Bracket &custom; clip", "Bracket &#xZZ; clip"] {
        assert!(matches!(preview(&with_title(text)), Err(Invalid)), "{text}");
    }
}
