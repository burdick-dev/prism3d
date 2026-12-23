//! Read optional metadata from the same staged gzip parts used to store a 3MF.

use std::io::{Cursor, Write};

use project_service::three_mf::{
    Limits, StagedPackage,
    metadata::{self, Metadata},
    stage,
};
use zip::{ZipWriter, write::SimpleFileOptions};

const MODEL: &str = "3D/3dmodel.model";
const RELS: &str = "_rels/.rels";
const THUMBNAIL: &str = "Metadata/thumbnail.png";
const COVER: &str = "Auxiliaries/Model Pictures/title_4_3.webp";
const PROFILE_PHOTO: &str = "Auxiliaries/Profile Pictures/profile.jpg";
const SETTINGS: &str = "Metadata/model_settings.config";
const MODEL_REL: &str = "http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel";
const THUMB_REL: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/thumbnail";

fn package(relationships: &str, parts: &[(&str, &[u8])]) -> StagedPackage {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in [
        ("[Content_Types].xml", b"<Types/>".as_slice()),
        (RELS, relationships.as_bytes()),
    ]
    .iter()
    .chain(parts)
    {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    stage(zip.finish().unwrap(), Limits::default()).unwrap()
}

fn relationships(entries: &str) -> String {
    format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{entries}</Relationships>"#
    )
}

fn read(staged: &StagedPackage) -> Metadata {
    metadata::read(staged.manifest(), |key| staged.open_blob(key))
}

fn png() -> Vec<u8> {
    png_with_width(1)
}

fn png_with_width(width: u32) -> Vec<u8> {
    let mut image = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::png::PngEncoder::new(&mut image),
        &vec![0; 3 * width as usize],
        width,
        1,
        image::ExtendedColorType::Rgb8,
    )
    .unwrap();
    image
}

fn webp() -> Vec<u8> {
    let mut image = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::webp::WebPEncoder::new_lossless(&mut image),
        &[0, 0, 0],
        1,
        1,
        image::ExtendedColorType::Rgb8,
    )
    .unwrap();
    image
}

fn jpeg() -> Vec<u8> {
    let mut image = Vec::new();
    image::ImageEncoder::write_image(
        image::codecs::jpeg::JpegEncoder::new(&mut image),
        &[0, 0, 0],
        1,
        1,
        image::ExtendedColorType::Rgb8,
    )
    .unwrap();
    image
}

#[test]
fn extracts_makerworld_text_and_prefers_the_embedded_model_photo() {
    let staged = package(
        &relationships(&format!(
            r#"<Relationship Id="thumbnail" Type="{THUMB_REL}" Target="/{THUMBNAIL}"/>"#
        )),
        &[
            (
                MODEL,
                br#"<m:model xmlns:m="http://schemas.microsoft.com/3dmanufacturing/core/2015/02">
                  <m:metadata name="Title"> Chameleon &amp; friends </m:metadata>
                  <m:metadata name="Designer">Artist &#x2603;</m:metadata>
                  <m:metadata name="Copyright">Not a license</m:metadata>
                  <m:metadata name="License">Standard Digital File License</m:metadata>
                  <m:metadata name="ProfileTitle"><![CDATA[Large / Small]]></m:metadata>
                  <m:metadata name="ProfileAuthor"> Pat  &amp; Lee </m:metadata>
                  <m:metadata name="DesignerCover">other-name.jpg</m:metadata>
                  <m:metadata name="Description">&amp;lt;p&amp;gt;A model &amp;amp; its stand.&amp;lt;/p&amp;gt;
                    &amp;lt;p&amp;gt;&amp;amp;nbsp;&amp;lt;/p&amp;gt;
                    &amp;lt;script&amp;gt;DROP SCRIPT&amp;lt;/script&amp;gt;&amp;lt;style&amp;gt;DROP STYLE&amp;lt;/style&amp;gt;
                    &amp;lt;p&amp;gt;Print&amp;amp;#160;a &amp;lt;strong&amp;gt;test&amp;lt;/strong&amp;gt;&amp;lt;br&amp;gt;Then scale.&amp;lt;/p&amp;gt;
                    &amp;lt;p&amp;gt;Display &amp;amp;lt;example&amp;amp;gt; literally.&amp;lt;/p&amp;gt;
                    &amp;lt;img src="https://example.invalid/ignore.jpg" alt="DROP IMAGE"&amp;gt;
                    &amp;lt;ul&amp;gt;&amp;lt;li&amp;gt;PLA&amp;lt;/li&amp;gt;&amp;lt;li&amp;gt;PETG&amp;lt;/li&amp;gt;&amp;lt;/ul&amp;gt;
                  </m:metadata>
                  <m:resources/>
                </m:model>"#,
            ),
            (PROFILE_PHOTO, b"profile picture, not a model cover"),
            (THUMBNAIL, &png()),
            (COVER, &webp()),
        ],
    );
    let actual = read(&staged);
    assert_eq!(actual.title.as_deref(), Some("Chameleon & friends"));
    assert_eq!(actual.creator.as_deref(), Some("Artist ☃"));
    assert_eq!(
        actual.license.as_deref(),
        Some("Standard Digital File License")
    );
    assert_eq!(actual.profile_title.as_deref(), Some("Large / Small"));
    assert_eq!(actual.profile_author.as_deref(), Some("Pat & Lee"));
    assert_eq!(
        actual.description.as_deref(),
        Some(
            "A model & its stand.\n\nPrint a test\nThen scale.\n\nDisplay <example> literally.\n\nPLA\nPETG"
        )
    );
    let cover = actual.cover.unwrap();
    assert_eq!(cover.path, COVER);
    assert_eq!(cover.content_type, "image/webp");
}

#[test]
fn profile_author_requires_an_explicit_model_level_value() {
    let staged = package(
        "",
        &[(
            MODEL,
            br#"<model>
                <metadata name="Designer">Model designer</metadata>
                <metadata name="Author">Model author</metadata>
                <metadata name="ProfileTitle">Draft by Pat</metadata>
                <resources><object><metadata name="ProfileAuthor">Object author</metadata></object></resources>
            </model>"#,
        )],
    );
    let actual = read(&staged);
    assert_eq!(actual.creator.as_deref(), Some("Model designer"));
    assert_eq!(actual.profile_title.as_deref(), Some("Draft by Pat"));
    assert_eq!(actual.profile_author, None);
}

#[test]
fn follows_the_package_relationship_to_root_model_and_thumbnail() {
    let staged = package(
        &relationships(&format!(
            r#"<Relationship Id="model" Type="{MODEL_REL}" Target="/Models/Project%20Root.model"/>
               <Relationship Id="thumbnail" Type="{THUMB_REL}" Target="Thumbnails/cover.png"/>"#
        )),
        &[
            (MODEL, b"<model><metadata name=\"Title\">Wrong model</metadata></model>"),
            (
                "Models/Project Root.model",
                br#"<model><metadata name="Title">Primary</metadata>
                   <metadata name="Creator">FreeCAD user</metadata>
                   <metadata name="Description">FreeCAD Model</metadata>
                   <resources><object><metadata name="License">Not project metadata</metadata></object></resources>
                </model>"#,
            ),
            ("Thumbnails/cover.png", &png()),
            (THUMBNAIL, &png()),
        ],
    );
    let actual = read(&staged);
    assert_eq!(actual.title.as_deref(), Some("Primary"));
    assert_eq!(actual.creator.as_deref(), Some("FreeCAD user"));
    assert_eq!(actual.description.as_deref(), Some("FreeCAD Model"));
    assert_eq!(actual.license, None);
    assert_eq!(actual.cover.unwrap().path, "Thumbnails/cover.png");
}

#[test]
fn follows_canonical_and_current_directory_relationship_targets() {
    for (model, thumbnail) in [
        ("3D/Primary.model", "Thumbnails/cover.png"),
        ("./3D/Primary.model", "./Thumbnails/cover.png"),
        ("/./3D/./Primary.model", "/./Thumbnails/./cover.png"),
    ] {
        let staged = package(
            &relationships(&format!(
                r#"<Relationship Id="model" Type="{MODEL_REL}" Target="{model}"/>
                   <Relationship Id="thumbnail" Type="{THUMB_REL}" Target="{thumbnail}"/>"#
            )),
            &[
                (
                    "3D/Primary.model",
                    br#"<model><metadata name="Title">Primary</metadata></model>"#,
                ),
                ("Thumbnails/cover.png", &png()),
            ],
        );
        let actual = read(&staged);
        assert_eq!(actual.title.as_deref(), Some("Primary"), "target {model}");
        assert_eq!(
            actual.cover.as_ref().map(|cover| cover.path.as_str()),
            Some("Thumbnails/cover.png"),
            "target {thumbnail}",
        );
    }
}

#[test]
fn keeps_only_the_first_model_and_four_distinct_linked_thumbnails() {
    let staged = package(
        &relationships(&format!(
            r#"<Relationship Id="ignored" Type="other" Target="3D/Ignored.model"/>
               <Relationship Id="first" Type="{MODEL_REL}" Target="3D/First.model"/>
               <Relationship Id="second" Type="{MODEL_REL}" Target="3D/Second.model"/>
               <Relationship Id="thumb1" Type="{THUMB_REL}" Target="one.png"/>
               <Relationship Id="duplicate" Type="{THUMB_REL}" Target="ONE.png"/>
               <Relationship Id="thumb2" Type="{THUMB_REL}" Target="two.png"/>
               <Relationship Id="thumb3" Type="{THUMB_REL}" Target="three.png"/>
               <Relationship Id="thumb4" Type="{THUMB_REL}" Target="four.png"/>
               <Relationship Id="thumb5" Type="{THUMB_REL}" Target="five.png"/>"#
        )),
        &[
            ("3D/Ignored.model", b"<model/>"),
            ("3D/First.model", b"<model/>"),
            ("3D/Second.model", b"<model/>"),
            ("one.png", b"not a PNG"),
            ("two.png", b"not a PNG"),
            ("three.png", b"not a PNG"),
            ("four.png", &png()),
            ("five.png", &png()),
        ],
    );
    let parts = metadata::candidate_parts(staged.manifest(), |key| staged.open_blob(key));
    assert_eq!(
        parts.iter().map(|part| part.path()).collect::<Vec<_>>(),
        [
            RELS,
            "3D/First.model",
            "one.png",
            "two.png",
            "three.png",
            "four.png"
        ]
    );
    assert_eq!(read(&staged).cover.unwrap().path, "four.png");
}

#[test]
fn reads_model_metadata_before_a_mesh_without_opening_object_parts() {
    let mut model =
        br#"<model><metadata name="Title">Front of big model</metadata><resources>"#.to_vec();
    model.extend(std::iter::repeat_n(b'<', 2 * 1024 * 1024));
    let staged = package(
        "<broken relationships",
        &[(MODEL, &model), ("3D/Objects/child.model", b"child mesh")],
    );
    let actual = metadata::read(staged.manifest(), |key| {
        let part = staged
            .manifest()
            .parts()
            .iter()
            .find(|part| part.digest() == key)
            .unwrap();
        assert!(
            matches!(part.path(), RELS | MODEL),
            "opened {}",
            part.path()
        );
        staged.open_blob(key)
    });
    assert_eq!(actual.title.as_deref(), Some("Front of big model"));
}

#[test]
fn counts_bambu_plate_records_instead_of_preview_images_or_plate_numbers() {
    let staged = package(
        "",
        &[
            (MODEL, b"<model/>"),
            (
                SETTINGS,
                br#"<config>
                   <object><plate/></object>
                   <plate><metadata key="plater_id" value="1"/></plate>
                   <plate><metadata key="plater_id" value="4"/></plate>
                </config>"#,
            ),
            ("Metadata/plate_1.png", &png()),
            ("Metadata/plate_4.png", &png()),
            ("Metadata/plate_no_light_4.png", &png()),
            ("Metadata/top_4.png", &png()),
        ],
    );
    assert_eq!(read(&staged).plate_count, Some(2));
}

#[test]
fn counts_only_recognized_numbered_bambu_json_when_settings_are_malformed() {
    let staged = package(
        "",
        &[
            (MODEL, b"<model/>"),
            (SETTINGS, b"<config><plate>"),
            (
                "Metadata/plate_2.json",
                br#"{"bbox_objects":[],"version":2}"#,
            ),
            (
                "Metadata/plate_7.json",
                br#"{"bbox_objects":[],"version":2}"#,
            ),
            ("Metadata/plate_8.json", b"{"),
            ("Metadata/plate_9.json", br#"{"unrelated":true}"#),
            (
                "Metadata/plate_no_light_7.json",
                br#"{"bbox_objects":[],"version":2}"#,
            ),
            ("Metadata/plate_1.png", &png()),
        ],
    );
    assert_eq!(read(&staged).plate_count, Some(2));
}

#[test]
fn rejects_unsafe_relationship_targets_and_fakes_but_keeps_an_embedded_fallback() {
    let staged = package(
        &relationships(&format!(
            r#"<Relationship Id="external" Type="{THUMB_REL}" TargetMode="External" Target="/content/external.png"/>
               <Relationship Id="url" Type="{THUMB_REL}" Target="//remote.invalid/image.png"/>
               <Relationship Id="scheme" Type="{THUMB_REL}" Target="https://remote.invalid/content/external.png"/>
               <Relationship Id="parent" Type="{THUMB_REL}" Target="./content/../private.png"/>
               <Relationship Id="traversal" Type="{THUMB_REL}" Target="/content/%2e%2e/private.png"/>
               <Relationship Id="encoded-dot" Type="{THUMB_REL}" Target="/content/%2e/external.png"/>
               <Relationship Id="empty" Type="{THUMB_REL}" Target="./content//external.png"/>
               <Relationship Id="encoded-backslash" Type="{THUMB_REL}" Target="./content%5cexternal.png"/>
               <Relationship Id="svg" Type="{THUMB_REL}" Target="/content/cover.svg"/>
               <Relationship Id="fake" Type="{THUMB_REL}" Target="/content/fake.png"/>"#
        )),
        &[
            (MODEL, b"<model>"),
            ("content/external.png", &png()),
            ("private.png", &png()),
            ("content/cover.svg", b"<svg/>"),
            ("content/fake.png", b"<svg/>"),
            (COVER, b"not actually WebP"),
            (THUMBNAIL, &png()),
        ],
    );
    let actual = read(&staged);
    assert_eq!(actual.title, None);
    assert_eq!(actual.plate_count, None);
    let cover = actual.cover.unwrap();
    assert_eq!(cover.path, THUMBNAIL);
    assert_eq!(cover.content_type, "image/png");
}

#[test]
fn prefetch_candidates_share_selection_without_opening_meshes_or_profile_photos() {
    let staged = package(
        &relationships(&format!(
            r#"<Relationship Id="thumbnail" Type="{THUMB_REL}" Target="/Thumbnails/extra.png"/>"#
        )),
        &[
            (MODEL, b"<model/>"),
            ("3D/Objects/child.model", b"mesh"),
            ("Thumbnails/extra.png", &png()),
            (COVER, &webp()),
            (PROFILE_PHOTO, b"profile picture"),
            (SETTINGS, b"<config/>"),
            (
                "Metadata/plate_2.json",
                br#"{"bbox_objects":[],"version":2}"#,
            ),
        ],
    );
    let relationships_key = staged
        .manifest()
        .parts()
        .iter()
        .find(|part| part.path() == RELS)
        .unwrap()
        .digest();
    let parts = metadata::candidate_parts(staged.manifest(), |key| {
        assert_eq!(key, relationships_key);
        staged.open_blob(key)
    });
    assert_eq!(
        parts.iter().map(|part| part.path()).collect::<Vec<_>>(),
        [
            RELS,
            MODEL,
            COVER,
            "Thumbnails/extra.png",
            SETTINGS,
            "Metadata/plate_2.json"
        ]
    );
}

#[test]
fn plain_description_preserves_newlines_and_isolates_invalid_metadata_values() {
    let staged = package(
        "",
        &[(
            MODEL,
            br#"<model>
                <metadata name="Title" />
                <metadata name="License">Invalid &unknown; entity</metadata>
                <metadata name="Creator"><nested>A source with nonscalar content</nested></metadata>
                <metadata name="Description">No HTML here &amp; no guess.

                Second paragraph.
                Last line.</metadata>
                <metadata name="ProfileTitle">Profile</metadata>
            </model>"#,
        )],
    );
    let actual = read(&staged);
    assert_eq!(actual.license, None);
    assert_eq!(actual.creator, None);
    assert_eq!(actual.title, None);
    assert_eq!(actual.profile_title.as_deref(), Some("Profile"));
    assert_eq!(
        actual.description.as_deref(),
        Some("No HTML here & no guess.\n\nSecond paragraph.\nLast line.")
    );
}

#[test]
fn escaped_description_preserves_a_bare_ampersand_and_decodes_spacing() {
    let staged = package(
        "",
        &[(
            MODEL,
            br#"<model><metadata name="Description"><![CDATA[&lt;p&gt;Salt & pepper&amp;nbsp;with oil&lt;/p&gt;]]></metadata></model>"#,
        )],
    );
    assert_eq!(
        read(&staged).description.as_deref(),
        Some("Salt & pepper with oil")
    );
}

#[test]
fn escaped_attribute_values_do_not_leak_into_descriptions_with_bare_ampersands() {
    let staged = package(
        "",
        &[(
            MODEL,
            br#"<model><metadata name="Description"><![CDATA[&lt;p title=&quot;a &gt; b&quot; alt=&apos;c &gt; d&apos;&gt;A & B &unknown;&lt;/p&gt;]]></metadata></model>"#,
        )],
    );
    assert_eq!(
        read(&staged).description.as_deref(),
        Some("A & B &unknown;")
    );
}

#[test]
fn drops_overlong_fields_and_keeps_metadata_precedence() {
    let long_label = "é".repeat(1024);
    let description = "x".repeat(32 * 1024);
    let model = format!(
        r#"<model>
            <metadata name="Title">{long_label}!</metadata>
            <metadata name="Title">{long_label}</metadata>
            <metadata name="Title">Later title</metadata>
            <metadata name="Creator">First creator</metadata>
            <metadata name="Designer">Old designer</metadata>
            <metadata name="Designer">New<!-- comment --> designer<?ignore me?></metadata>
            <metadata name="Designer">   </metadata>
            <metadata name="Author">Later author</metadata>
            <metadata name="ProfileAuthor">{long_label}!</metadata>
            <metadata name="ProfileAuthor">{long_label}</metadata>
            <metadata name="License">Invalid<embedded/></metadata>
            <metadata name="LicenseTerms"> Later&#32;license </metadata>
            <metadata name="Description">{description}!</metadata>
            <metadata name="Description">{description}</metadata>
        </model>"#
    );
    let staged = package("", &[(MODEL, model.as_bytes())]);
    let actual = read(&staged);
    assert_eq!(actual.title.as_deref(), Some(long_label.as_str()));
    assert_eq!(actual.creator.as_deref(), Some("New designer"));
    assert_eq!(actual.profile_author.as_deref(), Some(long_label.as_str()));
    assert_eq!(actual.license.as_deref(), Some("Later license"));
    assert_eq!(actual.description.as_deref(), Some(description.as_str()));
}

#[test]
fn only_accepts_bounded_and_decodable_rasters() {
    let mut oversize = png();
    oversize.resize(5 * 1024 * 1024, 0);
    let malformed = &png()[..33]; // Signature and IHDR without any image data.
    let cover_path = "Auxiliaries/Model Pictures/third.jpg";
    let staged = package(
        "",
        &[
            (MODEL, b"<model/>"),
            ("Auxiliaries/Model Pictures/0-oversize.png", &oversize),
            (
                "Auxiliaries/Model Pictures/1-too-wide.png",
                &png_with_width(4500),
            ),
            ("Auxiliaries/Model Pictures/2-header-only.png", malformed),
            (cover_path, &jpeg()),
        ],
    );
    let oversize = staged
        .manifest()
        .parts()
        .iter()
        .find(|part| part.path() == "Auxiliaries/Model Pictures/0-oversize.png")
        .unwrap();
    let actual = metadata::read(staged.manifest(), |key| {
        assert_ne!(key, oversize.digest(), "oversized part must not be opened");
        let mut gzip = Vec::new();
        std::io::Read::read_to_end(&mut staged.open_blob(key)?, &mut gzip)?;
        Ok(Cursor::new(gzip))
    });
    let cover = actual.cover.unwrap();
    assert_eq!(cover.path, cover_path);
    assert_eq!(cover.content_type, "image/jpeg");
}

#[test]
fn profile_photo_and_build_items_do_not_supply_missing_cover_or_plates() {
    let staged = package(
        "",
        &[
            (
                MODEL,
                b"<model><resources/><build><item/><item/></build></model>",
            ),
            (PROFILE_PHOTO, &jpeg()),
            ("Metadata/plate_no_light_1.png", &png()),
            ("Metadata/plate_5.png", &png()),
        ],
    );
    assert_eq!(read(&staged), Metadata::default());
}

#[test]
fn reads_standard_3mf_license_terms() {
    let staged = package(
        "",
        &[(
            MODEL,
            br#"<model>
                <metadata name="Copyright">Copyright is not a license</metadata>
                <metadata name="LicenseTerms">CC BY-SA 4.0</metadata>
            </model>"#,
        )],
    );
    assert_eq!(read(&staged).license.as_deref(), Some("CC BY-SA 4.0"));
}
