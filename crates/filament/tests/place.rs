use filament::place::Grid;
use filament::place::PlaceForm;
use filament::place::PlaceKind;
use filament::place::Spot;
use filament::place::check_position;
use filament::place::check_spot;

fn form(name: &str, kind: Option<PlaceKind>) -> PlaceForm {
    PlaceForm {
        name: name.to_string(),
        kind,
        ..PlaceForm::default()
    }
}

#[test]
fn a_place_needs_a_name_and_a_kind() {
    let place = form("  Shelf A ", Some(PlaceKind::Shelf))
        .check(None)
        .expect("place");
    assert_eq!(place.name, "Shelf A");
    assert!(form(" ", Some(PlaceKind::Shelf)).check(None).is_err());
    assert!(form("Shelf", None).check(None).is_err());
    assert!(
        form(&"x".repeat(61), Some(PlaceKind::Shelf))
            .check(None)
            .is_err()
    );
}

#[test]
fn a_shelf_or_cabinet_has_columns_and_rows_and_a_dryer_has_none() {
    let shelf = form("Cube shelf", Some(PlaceKind::Shelf)).check(None);
    assert_eq!(
        shelf.expect("shelf").grid,
        Some(Grid {
            columns: 1,
            rows: 1
        })
    );
    let cabinet = PlaceForm {
        columns: Some(3),
        rows: Some(2),
        dehumidifier: Some(true),
        ..form("Dry cabinet", Some(PlaceKind::Cabinet))
    }
    .check(None)
    .expect("cabinet");
    assert_eq!(
        cabinet.grid,
        Some(Grid {
            columns: 3,
            rows: 2
        })
    );
    assert!(cabinet.dehumidifier);
    let dryer = form("Sunlu", Some(PlaceKind::Dryer))
        .check(None)
        .expect("dryer");
    assert_eq!(dryer.grid, None);
    let dryer_with_rows = PlaceForm {
        rows: Some(2),
        ..form("Sunlu", Some(PlaceKind::Dryer))
    };
    assert!(dryer_with_rows.check(None).is_err());
}

#[test]
fn columns_and_rows_stay_between_one_and_ninety_nine() {
    for (columns, rows) in [(0, 1), (1, 0), (100, 1), (1, 100)] {
        let place = PlaceForm {
            columns: Some(columns),
            rows: Some(rows),
            ..form("Rack", Some(PlaceKind::Shelf))
        };
        assert!(place.check(None).is_err(), "{columns} × {rows}");
    }
}

#[test]
fn only_a_cabinet_has_a_dehumidifier() {
    let shelf = PlaceForm {
        dehumidifier: Some(true),
        ..form("Shelf", Some(PlaceKind::Shelf))
    };
    assert!(shelf.check(None).is_err());
}

#[test]
fn an_edit_keeps_the_kind() {
    let edited = form("Sunlu", Some(PlaceKind::Shelf))
        .check(Some(PlaceKind::Dryer))
        .expect("edit");
    assert_eq!(edited.kind, PlaceKind::Dryer);
}

const CUBE: Grid = Grid {
    columns: 3,
    rows: 2,
};
const BOOKCASE: Grid = Grid {
    columns: 1,
    rows: 3,
};

#[test]
fn a_spot_is_a_column_and_a_row_inside_the_place() {
    assert_eq!(
        check_spot(Some(CUBE), Some(3), Some(1)),
        Ok(Some(Spot { column: 3, row: 1 }))
    );
    assert!(check_spot(Some(CUBE), Some(4), Some(1)).is_err());
    assert!(check_spot(Some(CUBE), Some(1), Some(3)).is_err());
    assert!(check_spot(Some(CUBE), None, Some(1)).is_err());
    assert!(check_spot(Some(CUBE), Some(1), None).is_err());
}

#[test]
fn a_place_with_one_column_needs_only_the_row() {
    assert_eq!(
        check_spot(Some(BOOKCASE), None, Some(2)),
        Ok(Some(Spot { column: 1, row: 2 }))
    );
}

#[test]
fn a_spool_can_go_in_with_no_spot() {
    assert_eq!(check_spot(Some(CUBE), None, None), Ok(None));
    assert_eq!(check_spot(None, None, None), Ok(None));
    assert!(check_spot(None, None, Some(1)).is_err());
}

#[test]
fn a_position_is_inside_the_ams_and_only_an_ams_has_one() {
    assert_eq!(check_position(Some(4), Some(3)), Ok(Some(3)));
    assert_eq!(check_position(Some(4), None), Ok(None));
    assert_eq!(
        check_position(Some(1), Some(2)),
        Err("It has 1 position.".to_string())
    );
    assert!(check_position(Some(4), Some(0)).is_err());
    assert_eq!(
        check_position(None, Some(1)),
        Err("Only an AMS has positions.".to_string())
    );
}

#[test]
fn an_ams_is_renamed_and_nothing_else() {
    assert_eq!(
        form("  H2D left AMS ", None).rename(),
        Ok("H2D left AMS".to_string())
    );
    assert!(form(" ", None).rename().is_err());
    let resized = PlaceForm {
        rows: Some(2),
        ..form("H2D A", None)
    };
    assert!(resized.rename().is_err());
    assert!(form("H2D A", Some(PlaceKind::Shelf)).rename().is_err());
}

#[test]
fn a_kind_you_add_reads_back_from_how_it_is_stored() {
    for kind in [PlaceKind::Shelf, PlaceKind::Cabinet, PlaceKind::Dryer] {
        assert_eq!(PlaceKind::parse(kind.as_str()), Some(kind));
    }
    for stored in ["ams", "external", "used", "printer", ""] {
        assert_eq!(PlaceKind::parse(stored), None, "{stored}");
    }
}
