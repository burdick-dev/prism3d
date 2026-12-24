use std::sync::Arc;

use filament::details::{Details, guess_size};
use filament_service::Database;
use prism3d_contracts::{
    filament::stock_v1::{
        CatalogMatch, ColorId, FilamentId, Mass, Placement, SlotStock, SlotStockReader, Spot,
        StockMatch, StockMatcher, StockReadError, bind_stock_match,
    },
    host::identity_v1::bind_caller_audience,
    machines::materials_v1::{HolderPresence, SlotReport},
};
use sqlx::types::Json;
use uuid::Uuid;

use super::{Fixture, Subject, at, known_tag, source, spool};

const RED: &str = "0f6c2f6e-0001-4000-8000-000000000001";
const WHITE: &str = "0f6c2f6e-0001-4000-8000-000000000002";

#[tokio::test]
async fn registered_matching_returns_only_eligible_stock_in_inventory_order() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let storage = stocked(db, "600.125", RED).await;
    let holding = stocked(db, "600.124", RED).await;
    let ordered = stocked(db, "1000", RED).await;
    let removed = stocked(db, "900", RED).await;
    let archived = stocked(db, "750", RED).await;
    stocked(db, "599.999", RED).await;
    stocked(db, "900", WHITE).await;
    let shelf = put_on_shelf(db, storage).await;
    crate::owner_sql!(
        db,
        sqlx::query("update spools set on_order = true where id = $1").bind(ordered),
        execute
    )
    .unwrap();
    mark_archived_and_removed(db, archived, removed).await;

    let (grant, access) = bind_stock_match();
    let owner = fixture.owner_with_stock(None, Some(access));
    let query = StockMatch {
        material: "plA".into(),
        color: Some(ColorId(RED.into())),
        minimum: Mass(600_000),
    };
    assert_eq!(
        fixture.owner(None).match_stock(&grant, &query).await,
        Err(StockReadError::Forbidden)
    );
    assert_eq!(
        owner.match_stock(&bind_stock_match().0, &query).await,
        Err(StockReadError::Forbidden)
    );
    let found = owner.match_stock(&grant, &query).await.unwrap();
    assert_eq!(
        found
            .iter()
            .map(|row| (row.spool, row.remaining))
            .collect::<Vec<_>>(),
        [
            (storage.into(), Mass(600_125)),
            (holding.into(), Mass(600_124)),
        ]
    );
    assert_eq!(
        found[0].placement,
        Some(Placement {
            place: shelf.into(),
            spot: Spot::Storage {
                column: 2.try_into().unwrap(),
                row: 3.try_into().unwrap()
            },
        })
    );
    assert_eq!(found[1].placement, None);
}

async fn put_on_shelf(db: &Database, spool: Uuid) -> Uuid {
    let shelf = crate::owner_sql!(
        db,
        sqlx::query_scalar(
            "insert into places (id, kind, name, column_count, row_count, code)
             values ($1, 'shelf', 'Test shelf', 4, 4, 'SHF') returning id",
        )
        .bind(Uuid::new_v4()),
        fetch_one
    )
    .unwrap();
    crate::owner_sql!(
        db,
        sqlx::query("update spools set place_id = $2, spot_column = 2, spot_row = 3 where id = $1")
            .bind(spool)
            .bind(shelf),
        execute
    )
    .unwrap();
    shelf
}

async fn mark_archived_and_removed(db: &Database, archived: Uuid, removed: Uuid) {
    crate::owner_sql!(
        db,
        |time| sqlx::query(
            "update spools set archived_at = $3, archive_reason = 'Damaged' where id in ($1, $2)"
        )
        .bind(archived)
        .bind(removed)
        .bind(time(at(1))),
        execute
    )
    .unwrap();
    crate::owner_sql!(
        db,
        |time| sqlx::query("update spools set removed_at = $2 where id = $1")
            .bind(removed)
            .bind(time(at(1))),
        execute
    )
    .unwrap();
}

#[tokio::test]
async fn catalog_suggestion_tag_and_recorded_occupant_are_independent_slot_facts() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let subject = Subject::new();
    let tagged_id = stocked(db, "800", WHITE).await;
    let occupant = stocked(db, "700", RED).await;
    known_tag(db, tagged_id, at(1)).await;
    let mut machine = subject.current(at(2));
    let SlotReport::Loaded { details, .. } = &mut machine.holders[0].slots[0].report else {
        panic!("the fixture has a loaded slot");
    };
    details.brand = Some("Bambu Lab".into());
    details.product = Some("PLA Basic".into());
    details.rgb = Some([0xC4, 0x2F, 0x22]);
    fixture.source.set_current(machine.clone());
    let receiver = Arc::new(fixture.receiver());
    receiver.catch_up(db).await.unwrap();
    let owner = fixture.owner(Some(receiver));
    let target = subject.target();
    let caller = fixture.guest();
    let before = owner.resolve_slot(&caller, &target).await.unwrap();
    let destination = before.place.unwrap();
    assert_eq!(destination.spot, Spot::Ams(target.position.slot));
    crate::owner_sql!(
        db,
        sqlx::query("update spools set place_id = $2, position = 1 where id = $1")
            .bind(occupant)
            .bind(Uuid::from(destination.place)),
        execute
    )
    .unwrap();

    let slot = owner.resolve_slot(&caller, &target).await.unwrap();
    assert_eq!(slot.placed[0].spool, occupant.into());
    let tagged = slot.tagged.unwrap();
    assert_eq!(tagged.spool, tagged_id.into());
    assert_eq!(tagged.placement, None);
    assert_eq!(tagged.catalog_color, Some(ColorId(WHITE.into())));
    assert_eq!(
        slot.catalog_match,
        Some(CatalogMatch {
            filament: FilamentId("bambu-pla-basic".into()),
            color: ColorId(RED.into()),
        })
    );

    let SlotReport::Loaded { details, .. } = &mut machine.holders[0].slots[0].report else {
        panic!("the fixture has a loaded slot");
    };
    details.tag = None;
    fixture.source.set_current(machine);
    let tagless = owner.resolve_slot(&caller, &target).await.unwrap();
    assert_eq!(tagless.tagged, None);
    assert_eq!(tagless.catalog_match, slot.catalog_match);
    assert_eq!(tagless.placed, slot.placed);
}

#[tokio::test]
async fn an_absent_or_changed_holder_never_inherits_an_old_slot_mapping() {
    let fixture = Fixture::new().await;
    let subject = Subject::new();
    let caller = fixture.caller();
    let target = subject.target();
    let empty = SlotStock {
        place: None,
        tagged: None,
        placed: vec![],
        catalog_match: None,
    };
    assert_eq!(
        fixture.owner(None).resolve_slot(&caller, &target).await,
        Ok(empty.clone())
    );

    let mut machine = subject.current(at(2));
    fixture.source.set_current(machine.clone());
    let receiver = Arc::new(fixture.receiver());
    receiver.catch_up(&fixture.db.pool).await.unwrap();
    let owner = fixture.owner(Some(receiver));
    let mut wrong = subject.target();
    wrong.position.unit_serial = Some("AMS-B".try_into().unwrap());
    assert_eq!(owner.resolve_slot(&caller, &wrong).await, Ok(empty.clone()));
    machine.holders[0].presence = HolderPresence::Detached;
    fixture.source.set_current(machine);
    assert_eq!(owner.resolve_slot(&caller, &target).await, Ok(empty));
    let foreign = bind_caller_audience().0.issue(Uuid::from_u128(1));
    assert_eq!(
        owner.resolve_slot(&foreign, &target).await,
        Err(StockReadError::Identity(
            prism3d_contracts::host::identity_v1::IdentityError::NotAdmitted
        ))
    );
}

#[tokio::test]
async fn a_database_outage_is_not_an_empty_stock_result() {
    let fixture = Fixture::new().await;
    let (grant, access) = bind_stock_match();
    let owner = fixture.owner_with_stock(None, Some(access));
    let query = StockMatch {
        material: "PLA".into(),
        minimum: Mass(0),
        color: None,
    };
    fixture.db.close().await;
    assert_eq!(
        owner.match_stock(&grant, &query).await,
        Err(StockReadError::Unavailable)
    );
}

async fn stocked(db: &Database, remaining: &str, color: &str) -> Uuid {
    let catalog = source::catalog();
    let (filament, color_snapshot) = catalog.color(color).unwrap().unwrap();
    let size = guess_size(&filament, &color_snapshot, None, 1000.0, false);
    let details = Details::copy(&filament, &color_snapshot, size, catalog.version());
    let id = spool(db, 1000).await;
    crate::owner_sql!(
        db,
        sqlx::query_scalar(
            "update spools set remaining_weight_grams = cast(cast($1 as text) as decimal),
         catalog_id = $2, details = $3 where id = $4 returning id",
        )
        .bind(remaining)
        .bind(Uuid::parse_str(color).unwrap())
        .bind(Json(details))
        .bind(id),
        fetch_one
    )
    .unwrap()
}
