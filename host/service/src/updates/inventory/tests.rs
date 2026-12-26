use super::*;
use serde_json::{Value, json, to_vec};

const FIRST: &str = "2027.1.0-alpha.1";
const NEXT: &str = "2027.1.0-alpha.10";
const SITE: &str = "https://github.com/prism3d-app/prism3d/releases";

fn checksum(bytes: &[u8]) -> String {
    let mut hash = String::from("sha256:");
    for byte in Sha256::digest(bytes) {
        hash.push_str(&format!("{byte:02x}"));
    }
    hash
}

fn package(name: &str, version: &str, images: &[&str]) -> Value {
    let mut package = json!({
        "version":version, "status":"updated", "sha":"a".repeat(40), "downloads":{}, "oci":{}
    });
    let mut archives = vec![format!("{name}-{version}.tgz")];
    if !images.is_empty() {
        archives.push(format!("{name}-compose-{version}.tar.gz"));
        package["distributions"] = json!(["compose", "helm"]);
        package["upgrade"] = json!({
            "supported_from":[], "backup_required":true, "breaking_changes":true,
            "migration":"fresh install only",
            "manual_steps":"Preserve data and keys. Install into new databases; do not migrate an older alpha in place.",
            "recovery":"Keep the old installation and restore its matching backup with its original version."
        });
    }
    for archive in archives {
        package["downloads"][&archive] = json!({
            "digest": checksum(archive.as_bytes()),
            "url":format!("{SITE}/download/v{version}/{archive}")
        });
    }
    for image in images
        .iter()
        .copied()
        .chain([format!("charts/{name}").as_str()])
    {
        let key = format!("ghcr.io/prism3d-app/{image}:{version}");
        package["oci"][&key] = json!(checksum(key.as_bytes()));
    }
    package
}

fn matrix(version: &str, channel: &str) -> Value {
    let workshop = package(
        "prism3d",
        version,
        &["prism3d", "prism3d-projects", "prism3d-usb"],
    );
    json!({
        "schema":1, "channel":channel, "tag":format!("v{version}"),
        "sha":"a".repeat(40), "verified_on":"2027-01-20",
        "products":{
            "workshop":workshop, "filament":package("filament", version, &["prism3d-filament"]),
            "printers":{"status":"unavailable"}, "projects":{"status":"unavailable"}
        },
        "support":{"postgres":package("prism3d-postgres", version, &[])}
    })
}

fn skipped() -> Value {
    let mut record = matrix(NEXT, "alpha");
    let mut carried = matrix(FIRST, "alpha")["products"]["workshop"].take();
    carried["status"] = json!("unchanged");
    carried["sha"] = json!("b".repeat(40));
    record["products"]["workshop"] = carried;
    record
}

fn embed(item: &mut Value, bytes: &[u8]) {
    let encoded = STANDARD.encode(bytes);
    item["body"] = json!(format!(
        "Notes\r\n<!-- prism3d-release-v1:{encoded} -->\r\n"
    ));
    item["assets"][0]["digest"] = json!(checksum(bytes));
}

fn release(mut record: Value) -> Value {
    let mut assets = vec![json!({"name":"release.json","state":"uploaded"})];
    for unit in ["workshop", "filament"] {
        let entry = &record["products"][unit];
        if entry["status"] == "updated" {
            for (name, file) in entry["downloads"].as_object().unwrap() {
                assets.push(json!({"name":name, "state":"uploaded", "digest":file["digest"]}));
            }
        }
    }
    let mut item = json!({
        "draft":false, "prerelease":record["channel"] != "stable", "immutable":true,
        "tag_name":record["tag"], "target_commitish":"main", "published_at":"2027-01-21T00:00:00Z",
        "assets":assets, "html_url":"https://example.org/wrong"
    });
    record.sort_all_objects();
    let bytes = format!("{record:#}\n");
    embed(&mut item, bytes.as_bytes());
    item
}

fn workshop(items: &[Value], installed: &str) -> Result<Option<Update>, Invalid> {
    compare(&to_vec(items).unwrap(), Product::Prism3D, installed)
}

#[test]
fn only_the_pre_transfer_matrix_can_name_the_former_owner() {
    let published = "2026.12.0-alpha.1";
    let original = |version| {
        let text = matrix(version, "alpha")
            .to_string()
            .replace("prism3d-app", "burdick-dev");
        release(serde_json::from_str(&text).unwrap())
    };
    let update = workshop(&[original(published)], LEGACY).unwrap().unwrap();
    assert_eq!(update.notes, format!("{SITE}/tag/v{published}"));
    assert!(matches!(
        workshop(&[original(NEXT)], LEGACY),
        Err(Invalid::Package)
    ));
}

#[test]
fn only_public_versions_with_canonical_digits_can_be_checked() {
    for valid in ["0.1.0-alpha.1", "2026.12.0", "2027.1.1-beta.3", FIRST] {
        assert!(supported(valid));
    }
    for invalid in [
        "",
        "0.1.0-alpha.2",
        "v2027.1.0",
        "2027.1.0-rc.1",
        "2027.1.0-dev.10",
        "2027.1.0-alpha.0",
        "2027.1.0-alpha",
        "2027.1.0-beta.00",
        "2027.1.0-stable.1",
        "2027.1.0-alpha.1+local",
        "2027.1.0-alpha.1\n",
        "2027.1.0+local",
        "2027.1.0.1",
        "2027.01.0",
        "2027.0.0",
        "2027.13.0",
        "2027.1.01",
        "0207.1.0",
        "207.1.0",
        "2027.+1.0",
        "2027.1.",
        "2027.1.-1",
    ] {
        assert!(!supported(invalid), "{invalid}");
        assert!(matches!(workshop(&[], invalid), Err(Invalid::Version)));
    }
    let longest = format!("2027.1.{}", "8".repeat(120));
    assert!(supported(&longest));
    assert!(!supported(&format!("{longest}0")));
}

#[test]
fn skipped_workshop_uses_its_original_notes_and_full_fresh_install_guidance() {
    let latest = skipped();
    let guidance = latest["products"]["workshop"]["upgrade"].clone();
    let item = release(latest);
    let notice = workshop(std::slice::from_ref(&item), "0.1.0-alpha.1")
        .unwrap()
        .unwrap();
    assert_eq!(
        serde_json::to_value(notice).unwrap(),
        json!({
            "version":"2027.1.0-alpha.1",
            "notes":"https://github.com/prism3d-app/prism3d/releases/tag/v2027.1.0-alpha.1",
            "upgrade":guidance,
        })
    );
    assert_eq!(workshop(std::slice::from_ref(&item), FIRST).unwrap(), None);
    let bytes = to_vec(&[item]).unwrap();
    let filament = compare(&bytes, Product::Filament, FIRST).unwrap().unwrap();
    assert_eq!(filament.version, NEXT);
    assert_eq!(compare(&bytes, Product::Filament, NEXT).unwrap(), None);
    assert!(matches!(
        compare(&bytes, Product::Prism3D, NEXT),
        Err(Invalid::Stale)
    ));
}

#[test]
fn newest_channel_tag_uses_numbers_not_github_order_or_string_order() {
    for (old, new) in [
        ("2027.1.0-alpha.9", NEXT),
        ("2027.1.9-alpha.2", "2027.1.10-alpha.1"),
        ("2027.9.3-alpha.4", "2027.10.0-alpha.1"),
        ("2027.12.0-alpha.1", "2028.1.0-alpha.1"),
        (
            "2027.1.99999999999999999999-alpha.1",
            "2027.1.100000000000000000000-alpha.1",
        ),
    ] {
        let prior = release(matrix(old, "alpha"));
        let latest = release(matrix(new, "alpha"));
        for items in [[prior.clone(), latest.clone()], [latest, prior]] {
            assert_eq!(workshop(&items, old).unwrap().unwrap().version, new);
        }
    }
}

#[test]
fn beta_and_stable_keep_their_own_guidance_and_never_follow_rc_or_drafts() {
    let mut beta = matrix("2027.2.0-beta.2", "beta");
    let upgrade = &mut beta["products"]["workshop"]["upgrade"];
    upgrade["supported_from"] = json!(["2027.2.0-beta.1"]);
    upgrade["breaking_changes"] = json!(false);
    upgrade["migration"] = json!("automatic");
    let expected: Upgrade = serde_json::from_value(upgrade.clone()).unwrap();
    let mut draft = release(matrix("2028.1.0", "stable"));
    draft["draft"] = json!(true);
    let items = [
        draft,
        release(matrix("2027.8.1-rc.1", "rc")),
        release(beta),
        release(matrix("2027.1.1", "stable")),
    ];
    let notice = workshop(&items, "2027.2.0-beta.1").unwrap().unwrap();
    assert_eq!(notice.version, "2027.2.0-beta.2");
    assert_eq!(notice.upgrade, expected);
    assert_eq!(
        workshop(&items, "2027.1.0").unwrap().unwrap().version,
        "2027.1.1"
    );
    assert!(matches!(workshop(&items, FIRST), Err(Invalid::Missing)));
}

#[test]
fn canonical_guidance_uses_ascii_escapes_even_for_non_bmp_characters() {
    let mut record = matrix("2027.1.1", "stable");
    record["products"]["workshop"]["upgrade"]["migration"] = json!("clé 🔑");
    let mut item = release(record.clone());
    assert!(matches!(
        workshop(&[item.clone()], "2027.1.0"),
        Err(Invalid::Manifest)
    ));
    record.sort_all_objects();
    let bytes = format!("{record:#}\n").replace("clé 🔑", r"cl\u00e9 \ud83d\udd11");
    embed(&mut item, bytes.as_bytes());
    assert_eq!(
        workshop(&[item], "2027.1.0")
            .unwrap()
            .unwrap()
            .upgrade
            .migration,
        "clé 🔑"
    );
}

#[test]
fn only_the_original_immutable_alpha_can_lack_a_manifest() {
    let mut original = json!({
        "tag_name":"v0.1.0-alpha.1", "draft":false, "prerelease":true,
        "immutable":true, "published_at":"2026-12-10T12:00:00Z", "assets":[]
    });
    assert_eq!(workshop(&[original.clone()], LEGACY).unwrap(), None);
    assert!(matches!(
        workshop(&[original.clone()], FIRST),
        Err(Invalid::Stale)
    ));
    original["immutable"] = json!(false);
    assert!(matches!(
        workshop(&[original.clone()], LEGACY),
        Err(Invalid::Release)
    ));
    original["immutable"] = json!(true);
    original["assets"] = json!([{"name":"release.json", "state":"uploaded"}]);
    assert!(matches!(
        workshop(&[original.clone()], LEGACY),
        Err(Invalid::Manifest)
    ));
    original["assets"] = json!([]);
    original["tag_name"] = json!("v2027.1.0-alpha.1");
    assert!(matches!(
        workshop(&[original], LEGACY),
        Err(Invalid::Manifest)
    ));
}

#[test]
fn missing_or_ambiguous_publication_cannot_hide_behind_an_older_valid_release() {
    let prior = release(matrix(FIRST, "alpha"));
    assert!(matches!(workshop(&[], FIRST), Err(Invalid::Missing)));
    assert!(matches!(
        workshop(&[prior.clone(), prior.clone()], LEGACY),
        Err(Invalid::Release)
    ));
    for (field, value) in [
        ("immutable", json!(false)),
        ("prerelease", json!(false)),
        ("published_at", Value::Null),
        ("tag_name", json!("v2027.1.01-alpha.2")),
        ("tag_name", json!("2027.1.2-alpha.1")),
    ] {
        let mut latest = release(skipped());
        latest[field] = value;
        assert!(matches!(
            workshop(&[prior.clone(), latest], LEGACY),
            Err(Invalid::Release)
        ));
    }
    let mut latest = release(skipped());
    latest["body"] = json!("no manifest");
    assert!(matches!(
        workshop(&[prior, latest], LEGACY),
        Err(Invalid::Manifest)
    ));
}

#[test]
fn marker_must_be_unique_complete_and_final() {
    let original = release(skipped());
    let body = original["body"].as_str().unwrap();
    for bad in [
        format!("{body}{body}"),
        format!("{body}text"),
        body.replace(" -->", ""),
        body.replace("<!--", " <!--"),
    ] {
        let mut item = original.clone();
        item["body"] = json!(bad);
        assert!(matches!(workshop(&[item], LEGACY), Err(Invalid::Manifest)));
    }
    let mut item = original;
    item["body"] = json!("<!-- prism3d-release-v1:Zg -->");
    assert!(matches!(
        workshop(&[item], LEGACY),
        Err(Invalid::Encoding(_))
    ));
}

#[test]
fn digest_must_cover_exactly_the_canonical_bytes_including_the_newline() {
    let mut item = release(skipped());
    for (field, value) in [
        ("digest", json!(checksum(b"other"))),
        ("state", json!("pending")),
    ] {
        let mut bad = item.clone();
        bad["assets"][0][field] = value;
        assert!(matches!(workshop(&[bad], LEGACY), Err(Invalid::Manifest)));
    }
    let duplicate = item["assets"][0].clone();
    item["assets"].as_array_mut().unwrap().push(duplicate);
    assert!(matches!(workshop(&[item], LEGACY), Err(Invalid::Manifest)));
    let mut record = skipped();
    record.sort_all_objects();
    let mut item = release(record.clone());
    for text in [format!("{record:#}"), format!("{record}\n")] {
        embed(&mut item, text.as_bytes());
        assert!(matches!(
            workshop(&[item.clone()], LEGACY),
            Err(Invalid::Manifest)
        ));
    }
    let duplicate =
        format!("{record:#}\n").replace("\"schema\": 1,", "\"schema\": 1, \"schema\": 1,");
    embed(&mut item, duplicate.as_bytes());
    assert!(matches!(workshop(&[item], LEGACY), Err(Invalid::Json(_))));
}

#[test]
fn schema_dates_channel_and_source_identify_the_published_tag() {
    for (field, value) in [
        ("schema", json!(2)),
        ("tag", json!("v2027.1.0-alpha.8")),
        ("sha", json!("A".repeat(40))),
        ("channel", json!("beta")),
        ("verified_on", json!("2027-02-01")),
        ("verified_on", json!("2027-1-2")),
        ("verified_on", json!("0000-01-02")),
    ] {
        let mut record = skipped();
        record[field] = value;
        let mut item = release(record);
        item["tag_name"] = json!(format!("v{NEXT}"));
        assert!(matches!(workshop(&[item], LEGACY), Err(Invalid::Manifest)));
    }
    let mut item = release(skipped());
    item["target_commitish"] = json!("b".repeat(40));
    assert!(matches!(workshop(&[item], LEGACY), Err(Invalid::Manifest)));
    let mut record = skipped();
    record["verified_on"] = json!("2027-02-29");
    assert!(matches!(
        workshop(&[release(record)], LEGACY),
        Err(Invalid::Date(_))
    ));
}

#[test]
fn missing_support_or_a_malformed_product_is_not_a_valid_matrix() {
    let mut record = skipped();
    record["support"] = json!({});
    assert!(matches!(
        workshop(&[release(record)], LEGACY),
        Err(Invalid::Package)
    ));
    let mut record = skipped();
    record["products"]["workshop"]["status"] = json!("unavailable");
    assert!(matches!(
        workshop(&[release(record)], LEGACY),
        Err(Invalid::Json(_))
    ));
}

#[test]
fn updated_and_carried_versions_must_be_consistent_even_when_checking_the_other_product() {
    for (unit, field, value) in [
        ("workshop", "status", json!("updated")),
        ("workshop", "version", json!(NEXT)),
        ("workshop", "version", json!("2028.1.0-alpha.1")),
        ("workshop", "version", json!("2027.1.0-beta.1")),
        ("workshop", "sha", json!("bad")),
        ("workshop", "version", json!(LEGACY)),
        ("filament", "version", json!(FIRST)),
        ("filament", "sha", json!("d".repeat(40))),
        ("filament", "status", json!("unchanged")),
        ("printers", "status", json!("updated")),
    ] {
        let mut record = skipped();
        record["products"][unit][field] = value;
        assert!(matches!(
            workshop(&[release(record)], LEGACY),
            Err(Invalid::Package)
        ));
    }
}

#[test]
fn both_distributions_need_the_exact_product_images_chart_and_downloads() {
    for (field, value) in [
        ("oci", json!({})),
        ("distributions", json!(["compose"])),
        ("downloads", json!({})),
    ] {
        let mut record = skipped();
        record["products"]["workshop"][field] = value;
        assert!(matches!(
            workshop(&[release(record)], LEGACY),
            Err(Invalid::Package)
        ));
    }
    for (field, value) in [
        ("url", json!("https://example.org")),
        ("digest", json!("sha256:abc")),
    ] {
        let mut record = skipped();
        let file = "prism3d-2027.1.0-alpha.1.tgz";
        record["products"]["workshop"]["downloads"][file][field] = value;
        assert!(matches!(
            workshop(&[release(record)], LEGACY),
            Err(Invalid::Package)
        ));
    }
    let mut updated = release(matrix(FIRST, "alpha"));
    updated["assets"][1]["digest"] = json!(checksum(b"wrong"));
    assert!(matches!(
        workshop(&[updated], LEGACY),
        Err(Invalid::Package)
    ));
}

#[test]
fn stable_requires_explicit_guidance_even_without_a_supported_upgrade_path() {
    let mut record = matrix("2027.1.1", "stable");
    record["products"]["workshop"]["upgrade"]["supported_from"] = json!([" "]);
    assert!(matches!(
        workshop(&[release(record)], "2027.1.0"),
        Err(Invalid::Guidance)
    ));
}

#[test]
fn missing_or_changed_compatibility_is_not_an_alpha_prompt() {
    for (field, value) in [
        ("breaking_changes", json!(false)),
        ("backup_required", json!(false)),
        ("migration", json!("automatic")),
        ("manual_steps", json!(" ")),
        ("recovery", json!("none")),
        ("supported_from", json!(["0.1.0-alpha.1"])),
    ] {
        let mut record = skipped();
        record["products"]["workshop"]["upgrade"][field] = value;
        assert!(matches!(
            workshop(&[release(record)], LEGACY),
            Err(Invalid::Guidance)
        ));
    }
    let mut record = skipped();
    record["products"]["workshop"]
        .as_object_mut()
        .unwrap()
        .remove("upgrade");
    assert!(matches!(
        workshop(&[release(record)], LEGACY),
        Err(Invalid::Guidance)
    ));
}
