use prism3d_contracts::snapshots_v1::{
    CaptureSet, DatabaseFormat, ExternalRequirement, ManifestError, Module, OwnerVersion,
    SchemaVersion,
};

use super::{archive, capture, content, header, id, owner, pin, pins, reports, roster};

#[test]
fn standalone_manifest_records_exact_images_and_versions_without_optional_owners() {
    let captures = capture();
    let selection = captures.pin_request();
    assert_eq!(selection.key(), header().key);
    assert_eq!(selection.versions().collect::<Vec<_>>(), [pin().version]);
    let manifest = captures.complete(pins()).unwrap();

    assert_eq!(manifest.version(), 1);
    assert_eq!(manifest.header(), header());
    let images = manifest.images();
    assert_eq!(
        images.iter().map(|image| image.owner).collect::<Vec<_>>(),
        roster()
    );
    assert_eq!(images[2].image.id, id(22));
    assert_eq!(images[2].image.format, DatabaseFormat::SqliteOnlineBackup);
    assert_eq!(images[3].image.format, DatabaseFormat::PostgresExport);
    assert_eq!(images[2].image.owner_version, OwnerVersion(7));
    assert_eq!(images[2].image.schema_version, SchemaVersion(15));
    assert_eq!(images[2].image.content, content(42));
    assert_eq!(manifest.objects().collect::<Vec<_>>(), [pin()]);
    let requirements: std::collections::HashSet<_> = manifest.requirements().collect();
    assert_eq!(
        requirements,
        [
            ExternalRequirement::Key(id(80)),
            ExternalRequirement::Data(id(81))
        ]
        .into()
    );
}

#[test]
fn a_failed_installed_owner_cannot_be_treated_as_an_omitted_optional_owner() {
    let mut reports = reports();
    reports.remove(2);
    assert_eq!(
        CaptureSet::collect(header(), &roster(), reports).err(),
        Some(ManifestError::MissingOwner)
    );
}

#[test]
fn an_owner_export_from_another_cut_cannot_complete_a_snapshot() {
    let mut reports = reports();
    reports[2].key.id = id(4);
    assert_eq!(
        CaptureSet::collect(header(), &roster(), reports).err(),
        Some(ManifestError::WrongPoint)
    );
}

#[test]
fn a_duplicate_or_unexpected_owner_does_not_fill_another_owners_slot() {
    let mut duplicate = reports();
    duplicate[2] = duplicate[1].clone();
    assert_eq!(
        CaptureSet::collect(header(), &roster(), duplicate).err(),
        Some(ManifestError::UnexpectedOwner)
    );
    let mut wrong_role = reports();
    wrong_role[2].image.owner.module = Module::Machines;
    assert_eq!(
        CaptureSet::collect(header(), &roster(), wrong_role).err(),
        Some(ManifestError::UnexpectedOwner)
    );
}

#[test]
fn an_empty_or_ambiguous_roster_cannot_define_a_complete_installation() {
    for invalid in [
        vec![],
        vec![owner(10, Module::Host), owner(10, Module::Storage)],
        vec![owner(10, Module::Host), owner(11, Module::Host)],
    ] {
        assert_eq!(
            CaptureSet::collect(header(), &invalid, vec![]).err(),
            Some(ManifestError::InvalidRoster)
        );
    }
}

#[test]
fn a_missing_platform_owner_cannot_be_omitted_from_the_capture_roster() {
    let mut partial_roster = roster().to_vec();
    let mut partial_reports = reports();
    partial_roster.retain(|owner| owner.module != Module::Observations);
    partial_reports.retain(|report| report.image.owner.module != Module::Observations);
    assert_eq!(
        CaptureSet::collect(header(), &partial_roster, partial_reports).err(),
        Some(ManifestError::InvalidRoster)
    );
}

#[test]
fn conflicting_descriptors_cannot_redefine_a_published_version() {
    let mut reports = reports();
    let mut duplicate = archive();
    duplicate.content = content(18);
    reports[2].objects.push(duplicate);
    assert_eq!(
        CaptureSet::collect(header(), &roster(), reports).err(),
        Some(ManifestError::DuplicateReference)
    );
}

#[test]
fn a_pin_receipt_for_another_point_does_not_prove_protection() {
    let mut stale = pins();
    stale.key.id = id(4);
    assert_eq!(capture().complete(stale), Err(ManifestError::WrongPoint));
}

#[test]
fn an_unavailable_managed_version_leaves_the_snapshot_incomplete() {
    let mut partial = pins();
    partial.objects.clear();
    assert_eq!(capture().complete(partial), Err(ManifestError::MissingPin));
}

#[test]
fn duplicate_foreign_or_substituted_pins_do_not_complete_the_snapshot() {
    let mut foreign = pin();
    foreign.version.owner = id(10);
    let mut substitute = pin();
    substitute.version.reference.content = content(18);
    let mut unknown = pin();
    unknown.version.reference.object = id(61);
    for objects in [
        vec![pin(), pin()],
        vec![foreign],
        vec![substitute],
        vec![pin(), unknown],
    ] {
        let mut receipt = pins();
        receipt.objects = objects;
        assert_eq!(
            capture().complete(receipt),
            Err(ManifestError::UnexpectedPin)
        );
    }
}

#[test]
fn reordered_owner_reports_and_reference_lists_select_the_same_pin_set() {
    let mut first = reports();
    let mut second_archive = archive();
    second_archive.object = id(61);
    first[2].objects.push(second_archive);
    let mut second = first.clone();
    second[2].objects.reverse();
    second.reverse();

    let one = CaptureSet::collect(header(), &roster(), first).unwrap();
    let same = CaptureSet::collect(header(), &roster(), second).unwrap();
    assert_eq!(one.pin_request(), same.pin_request());
    assert_ne!(one.pin_request(), capture().pin_request());
}

#[test]
fn an_empty_managed_inventory_still_requires_the_correct_storage_receipt() {
    let mut reports = reports();
    reports[2].objects.clear();
    let set = CaptureSet::collect(header(), &roster(), reports).unwrap();
    let mut receipt = pins();
    receipt.objects.clear();

    assert_eq!(set.pin_request().versions().len(), 0);
    assert_eq!(set.complete(receipt).unwrap().objects().len(), 0);
}
