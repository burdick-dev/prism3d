use filament_service::Database;
use prism3d_contracts::{
    filament::ledger_v1::{
        CarryUsage, LedgerAction, LedgerCommand, LedgerError, LedgerReceipt, ReplaceSpool,
        ResolveAttribution, UsageLedger,
    },
    host::identity_v1::IdentityError,
};
use uuid::Uuid;

use super::{Fixture, Subject, at, spool, weight};

#[tokio::test]
async fn a_guest_cannot_read_attribution_or_replay_a_maintenance_command() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let stock = spool(db, 1000).await;
    let key = fixture.key(&Subject::new());
    let owner = fixture.owner(None);
    let command = replacement(stock, stock);
    let denied = LedgerError::Identity(IdentityError::Forbidden);
    assert_eq!(owner.attribution(&fixture.guest(), key).await, Err(denied));
    assert_eq!(owner.apply(&fixture.guest(), command).await, Err(denied));
    assert_eq!(owner.attribution(&fixture.caller(), key).await, Ok(None));
    assert_eq!(weight(db, stock).await, Some(1_000_000));
}

#[tokio::test]
async fn a_missing_source_and_an_on_order_replacement_are_distinct_refusals() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let stock = spool(db, 1000).await;
    let ordered = spool(db, 500).await;
    mark_ordered(db, ordered).await;
    let owner = fixture.owner(None);
    let caller = fixture.caller();
    assert_eq!(
        owner
            .apply(&caller, replacement(Uuid::nil(), ordered))
            .await,
        Err(LedgerError::Missing)
    );
    assert_eq!(
        owner.apply(&caller, replacement(stock, ordered)).await,
        Err(LedgerError::Refused)
    );
    assert_eq!(weight(db, stock).await, Some(1_000_000));
    assert_eq!(weight(db, ordered).await, Some(500_000));
}

#[tokio::test]
async fn resolving_to_on_order_stock_keeps_the_review_valid_for_an_eligible_spool() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let subject = Subject::new();
    let ordered = spool(db, 1000).await;
    let stocked = spool(db, 800).await;
    mark_ordered(db, ordered).await;
    let key = fixture.key(&subject);
    fixture.source.usage(subject.print(1, at(2), 76.0));
    fixture.receiver().catch_up(db).await.unwrap();
    let owner = fixture.owner(None);
    let caller = fixture.caller();
    let before = owner.attribution(&caller, key).await.unwrap().unwrap();
    let expected = before.revision;
    let command = |spool: Uuid| LedgerCommand {
        id: Uuid::new_v4().into(),
        action: LedgerAction::Resolve(ResolveAttribution {
            key,
            expected,
            spool: spool.into(),
        }),
    };
    assert_eq!(
        owner.apply(&caller, command(ordered)).await,
        Err(LedgerError::Refused)
    );
    assert_eq!(owner.attribution(&caller, key).await, Ok(Some(before)));
    assert_eq!(weight(db, ordered).await, Some(1_000_000));
    let LedgerReceipt::Resolved { charge, .. } =
        owner.apply(&caller, command(stocked)).await.unwrap()
    else {
        panic!("an eligible spool resolves the reviewed fact")
    };
    assert_eq!(charge.spool(), stocked.into());
    assert_eq!(weight(db, stocked).await, Some(768_000));
}

#[tokio::test]
async fn an_invalid_saved_charge_fences_the_retry_without_changing_attribution_or_stock() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let subject = Subject::new();
    let target = spool(db, 1000).await;
    let key = fixture.key(&subject);
    fixture.source.usage(subject.print(1, at(2), 76.0));
    fixture.receiver().catch_up(db).await.unwrap();
    let owner = fixture.owner(None);
    let caller = fixture.caller();
    let before = owner.attribution(&caller, key).await.unwrap().unwrap();
    let command = LedgerCommand {
        id: Uuid::new_v4().into(),
        action: LedgerAction::Resolve(ResolveAttribution {
            key,
            expected: before.revision,
            spool: target.into(),
        }),
    };
    let LedgerReceipt::Resolved { charge, .. } = owner.apply(&caller, command).await.unwrap()
    else {
        panic!("review records a resolved charge")
    };
    assert_eq!(charge.spool(), target.into());
    let assigned = owner.attribution(&caller, key).await.unwrap().unwrap();
    assert_ne!(before.revision, assigned.revision);
    assert_eq!(weight(db, target).await, Some(960_000));

    // Simulate an inconsistent restored receipt without rewriting the retained usage.
    let corruption = match db {
        Database::Postgres(_) => {
            "update filament_ledger_receipts set receipt = jsonb_set(receipt, '{Resolved,deducted}', '90000') where operation = $1"
        }
        Database::Sqlite(_) => {
            "update filament_ledger_receipts set receipt = json_set(receipt, '$.Resolved.deducted', 90000) where operation = $1"
        }
    };
    crate::owner_sql!(
        db,
        sqlx::query(corruption).bind(Uuid::from(command.id)),
        execute
    )
    .unwrap();
    assert_eq!(
        owner.apply(&caller, command).await,
        Err(LedgerError::HistoryUnverifiable)
    );
    assert_eq!(owner.attribution(&caller, key).await, Ok(Some(assigned)));
    assert_eq!(weight(db, target).await, Some(960_000));
}

#[tokio::test]
async fn unreadable_receipts_and_missing_history_are_not_permission_to_repeat_a_change() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let from = spool(db, 1000).await;
    let to = spool(db, 500).await;
    let owner = fixture.owner(None);
    let caller = fixture.caller();
    let command = replacement(from, to);
    let receipt = owner.apply(&caller, command).await.unwrap();
    crate::owner_sql!(
        db,
        sqlx::query("update filament_ledger_receipts set receipt = '{}' where operation = $1")
            .bind(Uuid::from(command.id)),
        execute
    )
    .unwrap();
    assert_eq!(
        owner.apply(&caller, command).await,
        Err(LedgerError::HistoryUnverifiable)
    );
    crate::owner_sql!(
        db,
        sqlx::query("delete from filament_inventory_history"),
        execute
    )
    .unwrap();
    assert_eq!(
        owner.apply(&caller, command).await,
        Err(LedgerError::HistoryUnverifiable)
    );
    assert_eq!(weight(db, from).await, None);
    assert_eq!(weight(db, to).await, Some(500_000));
    assert!(
        matches!(receipt, LedgerReceipt::Replaced { replacement, .. } if replacement == to.into())
    );
    fixture.db.close().await;
    assert_eq!(
        owner.apply(&caller, command).await,
        Err(LedgerError::Unavailable)
    );
}

#[tokio::test]
async fn a_failed_receipt_write_rolls_back_replacement_and_allows_the_same_command_to_retry() {
    let fixture = Fixture::new().await;
    let db = &fixture.db.pool;
    let from = spool(db, 1000).await;
    let to = spool(db, 500).await;
    let command = replacement(from, to);
    let owner = fixture.owner(None);
    let caller = fixture.caller();

    if let Database::Postgres(pool) = db {
        sqlx::query(
            "create function refuse_receipt() returns trigger language plpgsql as
             $$ begin raise exception 'fixture receipt write refused'; end $$",
        )
        .execute(pool)
        .await
        .unwrap();
    }
    let reject = match db {
        Database::Postgres(_) => {
            "create trigger reject_receipt before insert on filament_ledger_receipts
             for each row execute function refuse_receipt()"
        }
        Database::Sqlite(_) => {
            "create trigger reject_receipt before insert on filament_ledger_receipts
             begin select raise(abort, 'fixture receipt write refused'); end"
        }
    };
    crate::owner_sql!(db, sqlx::query(reject), execute).unwrap();
    assert_eq!(
        owner.apply(&caller, command).await,
        Err(LedgerError::Unavailable)
    );
    assert_eq!(weight(db, from).await, Some(1_000_000));
    assert_eq!(weight(db, to).await, Some(500_000));

    let restore = match db {
        Database::Postgres(_) => "drop trigger reject_receipt on filament_ledger_receipts",
        Database::Sqlite(_) => "drop trigger reject_receipt",
    };
    crate::owner_sql!(db, sqlx::query(restore), execute).unwrap();
    let receipt = owner.apply(&caller, command).await.unwrap();
    assert_eq!(owner.apply(&caller, command).await, Ok(receipt));
    assert_eq!(weight(db, from).await, None);
    assert_eq!(weight(db, to).await, Some(500_000));
}

async fn mark_ordered(db: &Database, spool: Uuid) {
    crate::owner_sql!(
        db,
        sqlx::query("update spools set on_order = true where id = $1").bind(spool),
        execute
    )
    .unwrap();
}

fn replacement(from: Uuid, to: Uuid) -> LedgerCommand {
    LedgerCommand {
        id: Uuid::new_v4().into(),
        action: LedgerAction::Replace(ReplaceSpool {
            from: from.into(),
            replacement: to.into(),
            carry_usage: CarryUsage::KeepHistoryOnly,
        }),
    }
}
