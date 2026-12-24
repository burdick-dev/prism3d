use super::*;

/// A pool that never connects, and gives up at once: a read through it fails.
fn unread() -> Pool {
    let nowhere = sqlx::postgres::PgConnectOptions::new()
        .host("127.0.0.1")
        .port(1);
    Pool::Postgres(
        sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(200))
            .connect_lazy_with(nowhere),
    )
}

#[tokio::test]
async fn a_websocket_closes_when_it_can_not_tell_which_spools_changed() {
    let pool = unread();
    let reset = Ok(changes::Message::Reset);
    let mut seen = Seen::default();
    assert_eq!(events(&pool, reset, Watched::Every, &mut seen).await, None);
    let behind = Err(RecvError::Lagged(3));
    assert_eq!(events(&pool, behind, Watched::Every, &mut seen).await, None);
    let mut any = changes::Changed::default();
    any.add("spools:");
    let any = Ok(changes::Message::Changed(any));
    assert_eq!(events(&pool, any, Watched::One(1), &mut seen).await, None);
}

#[tokio::test]
async fn a_change_to_no_spool_sends_nothing_and_keeps_the_websocket_open() {
    let mut places = changes::Changed::default();
    places.add("places:7");
    let places = Ok(changes::Message::Changed(places));
    assert_eq!(
        events(&unread(), places, Watched::Every, &mut Seen::default()).await,
        Some(Vec::new())
    );
}

#[tokio::test]
async fn a_websocket_closes_when_it_can_not_read_a_changed_spool() {
    let mut spool = changes::Changed::default();
    spool.add("spools:R7KQ");
    let spool = Ok(changes::Message::Changed(spool));
    let mut seen = Seen::default();
    assert_eq!(
        events(&unread(), spool, Watched::Every, &mut seen).await,
        None
    );
}

#[tokio::test]
async fn a_websocket_stays_open_while_its_address_can_not_be_checked() {
    let admitted = Admitted {
        caller: "192.168.1.42".parse().expect("address"),
        entry: Uuid::nil(),
    };
    assert!(still_admitted(&unread(), admitted).await);
}

#[test]
fn an_event_carries_the_spool_as_spoolman_sends_it() {
    let spool = json!({ "id": 57 });
    assert_eq!(
        event("updated", "spool", "2026-12-18T09:15:02Z", spool),
        json!({
            "type": "updated",
            "resource": "spool",
            "date": "2026-12-18T09:15:02Z",
            "payload": { "id": 57 },
        })
    );
}

#[tokio::test]
async fn one_filament_or_vendor_never_sends_and_never_closes() {
    let reset = Ok(changes::Message::Reset);
    let mut seen = Seen::default();
    let sent = events(&unread(), reset, Watched::Quiet, &mut seen).await;
    assert_eq!(sent, Some(Vec::new()));
}

#[test]
fn a_filament_or_vendor_numbered_since_the_websocket_opened_is_sent_once_as_added() {
    let spool = |filament: i64, vendor: Option<i64>| {
        let mut filament = json!({ "id": filament, "name": "PLA" });
        if let Some(vendor) = vendor {
            filament["vendor"] = json!({ "id": vendor, "name": "Prusament" });
        }
        Some(json!({ "id": 1, "filament": filament }))
    };
    let spools = [
        spool(4, Some(2)),
        spool(5, Some(3)),
        spool(5, Some(3)),
        spool(6, None),
        None,
    ];
    let date = "2026-12-18T09:15:02Z";
    let mut seen = Seen {
        filament: 4,
        vendor: 2,
    };
    let sent = first_shown(&spools, &mut seen, date, Watched::All);
    let named: Vec<(String, i64)> = sent
        .iter()
        .map(|event| {
            assert_eq!(event["type"], "added");
            let resource = event["resource"].as_str().unwrap().to_string();
            (resource, event["payload"]["id"].as_i64().unwrap())
        })
        .collect();
    let expected = [("filament", 5), ("vendor", 3), ("filament", 6)];
    assert_eq!(
        named,
        expected.map(|(resource, id)| (resource.to_string(), id))
    );
    assert_eq!(
        seen,
        Seen {
            filament: 6,
            vendor: 3
        }
    );
    assert!(first_shown(&spools, &mut seen, date, Watched::All).is_empty());
    let mut seen = Seen::default();
    let vendors = first_shown(&spools, &mut seen, date, Watched::Vendors);
    assert_eq!(vendors.len(), 2);
    assert_eq!(
        seen,
        Seen {
            filament: 6,
            vendor: 3
        }
    );
    let mut seen = Seen::default();
    assert!(first_shown(&spools, &mut seen, date, Watched::Every).is_empty());
    assert_eq!(
        seen.filament, 6,
        "a spool websocket still counts what it saw"
    );
}
