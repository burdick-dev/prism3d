mod support;

use std::{future::Future, num::NonZeroU32, pin::Pin, sync::atomic::AtomicBool, time::Instant};

use prism3d_contracts::{
    filament::stock_v1::{
        CatalogMatch, ColorId, ConfirmPlacement, FilamentId, MachinePlacementWriter, Mass, PlaceId,
        Placement, PlacementError, PlacementExpectation, PlacementIntent, PlacementResult,
        SlotStock, SlotStockReader, SpoolId, Spot, StockMatch, StockMatchAccess, StockMatchGrant,
        StockMatcher, StockReadError, StockSpool, VERSION, bind_stock_match,
    },
    host::identity_v1::Caller,
    machines::{
        Position, ReportedTag,
        materials_v1::Availability,
        readiness_v1::{
            PlacementCheck, PlacementError as MachinesError, PlacementReport, PlacementRequirement,
            PlacementSnapshot, PlacementState, PlacementTarget, bind_filament_placement,
        },
    },
};
use uuid::Uuid;

use support::resolve;

struct Inventory {
    access: StockMatchAccess,
    stock: Vec<StockSpool>,
    unavailable: AtomicBool,
}

impl StockMatcher for Inventory {
    fn match_stock<'a>(
        &'a self,
        grant: &'a StockMatchGrant,
        query: &'a StockMatch,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<StockSpool>, StockReadError>> + Send + 'a>> {
        Box::pin(async move {
            use std::sync::atomic::Ordering::Relaxed;

            self.access.authorize(grant)?;
            if self.unavailable.load(Relaxed) {
                return Err(StockReadError::Unavailable);
            }
            Ok(self
                .stock
                .iter()
                .filter(|spool| query.matches(spool))
                .cloned()
                .collect())
        })
    }
}

fn spool(id: u128, material: Option<&str>, color: &str, weight: u64) -> StockSpool {
    StockSpool {
        spool: Uuid::from_u128(id).into(),
        material: material.map(str::to_owned),
        catalog_color: Some(ColorId(color.to_owned())),
        remaining: Mass(weight),
        placement: None,
    }
}

#[test]
fn match_uses_inventory_weight_and_exact_color_and_includes_holding() {
    let (grant, access) = bind_stock_match();
    let stock = Inventory {
        access,
        stock: vec![
            spool(1, Some("PLA"), "orange", 40_000),
            spool(2, Some("PLA"), "yellow", 50_000),
            spool(3, Some("PLA"), "orange", 39_999),
            spool(4, Some("PETG"), "orange", 90_000),
            spool(5, None, "orange", 90_000),
        ],
        unavailable: false.into(),
    };
    let query = StockMatch {
        material: "pla".into(),
        color: Some(ColorId("orange".into())),
        minimum: Mass(40_000),
    };
    assert_eq!(
        resolve(stock.match_stock(&grant, &query)),
        Ok(vec![spool(1, Some("PLA"), "orange", 40_000)])
    );
    let material_only = StockMatch {
        color: None,
        ..query
    };
    assert_eq!(
        resolve(stock.match_stock(&grant, &material_only)),
        Ok(vec![
            spool(1, Some("PLA"), "orange", 40_000),
            spool(2, Some("PLA"), "yellow", 50_000),
        ])
    );
}

#[test]
fn foreign_grant_cannot_probe_availability_and_healthy_no_match_is_not_outage() {
    let (grant, access) = bind_stock_match();
    let (foreign, _) = bind_stock_match();
    let stock = Inventory {
        access,
        stock: Vec::new(),
        unavailable: true.into(),
    };
    let query = StockMatch {
        material: "PLA".into(),
        color: None,
        minimum: Mass(1),
    };
    assert_eq!(
        resolve(stock.match_stock(&foreign, &query)),
        Err(StockReadError::Forbidden)
    );
    assert_eq!(
        resolve(stock.match_stock(&grant, &query)),
        Err(StockReadError::Unavailable)
    );
    stock
        .unavailable
        .store(false, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(resolve(stock.match_stock(&grant, &query)), Ok(vec![]));
}

#[test]
fn a_new_sensor_reading_invalidates_an_unreported_slot_even_with_same_stock() {
    let destination = Placement {
        place: Uuid::from_u128(6).into(),
        spot: Spot::Unnumbered,
    };
    let occupant: SpoolId = Uuid::from_u128(1).into();
    let (_, machines) = bind_filament_placement();
    let snapshot = PlacementSnapshot {
        target: PlacementTarget {
            machine: Uuid::from_u128(8).into(),
            position: Position {
                holder: "external".try_into().unwrap(),
                unit_serial: None,
                slot: NonZeroU32::MIN,
            },
        },
        configuration: Uuid::from_u128(10).into(),
        revision: Uuid::from_u128(11).into(),
        availability: Availability::Online,
        state: PlacementState::ManualExternal,
    };
    let at = Instant::now();
    let review = machines.review(snapshot.clone(), at).unwrap();
    let command = ConfirmPlacement {
        spool: occupant,
        reviewed: &review,
        expected: PlacementExpectation {
            destination,
            occupants: vec![occupant],
        },
        intent: PlacementIntent::TransferFrom(Uuid::from_u128(7).into()),
    };
    assert_eq!(command.expected.check(destination, &[occupant]), Ok(()));
    let checked = PlacementCheck {
        destination: &snapshot.target,
        reviewed: command.reviewed,
        requirement: command.intent.requirement(),
    };
    let reported = PlacementSnapshot {
        state: PlacementState::AttachedExternal(PlacementReport::Empty),
        revision: Uuid::from_u128(12).into(),
        ..snapshot.clone()
    };
    assert_eq!(
        machines.fence(checked, Some(&reported), at, ()).err(),
        Some(MachinesError::Changed)
    );
    let current = machines.review(reported.clone(), at).unwrap();
    let checked = PlacementCheck {
        destination: &reported.target,
        reviewed: &current,
        requirement: command.intent.requirement(),
    };
    assert_eq!(
        machines.fence(checked, Some(&reported), at, ()).err(),
        Some(MachinesError::NotUnreportedExternal)
    );
}

#[test]
fn a_place_only_request_and_a_tag_link_require_different_machine_evidence() {
    let tag = ReportedTag {
        kind: "invented".into(),
        value: "SAMPLE".into(),
    };
    assert_eq!(
        PlacementIntent::PlaceOnly.requirement(),
        PlacementRequirement::Unchanged
    );
    assert_eq!(
        PlacementIntent::LinkTag(tag.clone()).requirement(),
        PlacementRequirement::ReportedTag(&tag)
    );
}

#[test]
fn current_report_does_not_hide_a_changed_occupant_or_place() {
    let place: PlaceId = Uuid::from_u128(6).into();
    let destination = Placement {
        place,
        spot: Spot::Ams(NonZeroU32::MIN),
    };
    let expectation = PlacementExpectation {
        destination,
        occupants: vec![],
    };
    assert_eq!(
        expectation.check(destination, &[Uuid::nil().into()]),
        Err(PlacementError::Changed)
    );
    assert_eq!(
        expectation.check(
            Placement {
                place: Uuid::nil().into(),
                ..destination
            },
            &[],
        ),
        Err(PlacementError::Changed)
    );
}

type SlotCall =
    for<'a> fn(
        &'a dyn SlotStockReader,
        &'a Caller,
        &'a PlacementTarget,
    ) -> Pin<Box<dyn Future<Output = Result<SlotStock, StockReadError>> + Send + 'a>>;
type PlacementCall = for<'a> fn(
    &'a dyn MachinePlacementWriter,
    &'a Caller,
    &'a ConfirmPlacement<'a>,
) -> Pin<
    Box<dyn Future<Output = Result<PlacementResult, PlacementError>> + Send + 'a>,
>;

#[test]
fn v1_pins_the_person_scoped_slot_and_placement_calls() {
    let _: SlotCall = |port, caller, query| port.resolve_slot(caller, query);
    let _: PlacementCall = |port, caller, command| port.confirm_placement(caller, command);
    let intent = PlacementIntent::TransferFrom(Uuid::nil().into());
    match intent {
        PlacementIntent::PlaceOnly => panic!("transfer must carry the former place"),
        PlacementIntent::LinkTag(_) => panic!("transfer is not a tag link"),
        PlacementIntent::TransferFrom(place) => assert_eq!(Uuid::from(place), Uuid::nil()),
    }
    assert_eq!(VERSION, 1);
}

#[test]
fn an_external_client_can_represent_placed_stock_without_a_tag_and_a_different_catalog_suggestion()
{
    let at = Placement {
        place: Uuid::from_u128(6).into(),
        spot: Spot::Unnumbered,
    };
    let specimen = SlotStock {
        place: Some(at),
        placed: vec![StockSpool {
            placement: Some(at),
            ..spool(4, Some("PETG"), "yellow", 39_000)
        }],
        tagged: None,
        catalog_match: Some(CatalogMatch {
            filament: FilamentId("brand-pla".into()),
            color: ColorId("red".into()),
        }),
    };
    let SlotStock {
        place,
        placed,
        tagged,
        catalog_match,
    } = specimen;
    assert_eq!(place, Some(at));
    assert_eq!(tagged, None);
    assert_eq!(placed[0].catalog_color, Some(ColorId("yellow".into())));
    assert_eq!(catalog_match.unwrap().color, ColorId("red".into()));
}
