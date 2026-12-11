use filament::place::PlaceForm;
use filament::place::PlaceKind;
use uuid::Uuid;

fn form(
    name: &str,
    kind: Option<PlaceKind>,
    parent: Option<Uuid>,
    capacity: Option<i32>,
) -> PlaceForm {
    PlaceForm {
        name: name.to_string(),
        kind,
        parent_id: parent,
        capacity,
    }
}

#[test]
fn a_place_needs_a_name_and_a_kind() {
    let place = form("  Shelf A ", Some(PlaceKind::Shelf), None, Some(12))
        .check(None)
        .expect("place");
    assert_eq!(place.name, "Shelf A");
    assert_eq!(place.capacity, Some(12));
    assert!(
        form(" ", Some(PlaceKind::Shelf), None, None)
            .check(None)
            .is_err()
    );
    assert!(form("Shelf", None, None, None).check(None).is_err());
    assert!(
        form(&"x".repeat(61), Some(PlaceKind::Shelf), None, None)
            .check(None)
            .is_err()
    );
}

#[test]
fn an_edit_keeps_the_kind_and_a_dryer_stands_alone() {
    let edited = form("Sunlu", Some(PlaceKind::Shelf), None, Some(2))
        .check(Some(PlaceKind::Dryer))
        .expect("edit");
    assert_eq!(edited.kind, PlaceKind::Dryer);
    let inside = form(
        "Sunlu",
        Some(PlaceKind::Dryer),
        Some(Uuid::from_u128(7)),
        None,
    )
    .check(None);
    assert!(inside.is_err());
    let box_in_shelf = form(
        "Dry box 1",
        Some(PlaceKind::Shelf),
        Some(Uuid::from_u128(7)),
        Some(4),
    )
    .check(None);
    assert!(box_in_shelf.is_ok());
}

#[test]
fn a_capacity_is_at_least_one() {
    assert!(
        form("Shelf", Some(PlaceKind::Shelf), None, Some(0))
            .check(None)
            .is_err()
    );
}
