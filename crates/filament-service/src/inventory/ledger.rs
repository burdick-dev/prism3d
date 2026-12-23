use std::{fmt::Display, future::Future, num::NonZeroU64, pin::Pin};

use prism3d_contracts::{
    filament::{
        ledger_v1::{
            Attribution, CarryUsage, Charge, LedgerAction, LedgerCommand, LedgerError,
            LedgerReceipt, Mapping, UsageKey, UsageLedger,
        },
        stock_v1::Mass,
    },
    host::identity_v1::{Action, Admission, Caller, IdentityError},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::types::Json;
use uuid::Uuid;

use super::Owner;
use crate::{Failure, deleting, history::Change, machines::CatchUpError, print_usage};

impl UsageLedger for Owner {
    fn attribution<'a>(
        &'a self,
        caller: &'a Caller,
        key: UsageKey,
    ) -> Pin<Box<dyn Future<Output = Result<Option<Attribution>, LedgerError>> + Send + 'a>> {
        Box::pin(async move {
            self.inventory_principal(caller).await?;
            let mut tx = self.pool.begin().await.map_err(database)?;
            print_usage::lock(&mut tx).await.map_err(database)?;
            check_history(&mut tx).await?;
            let attribution = print_usage::find(&mut *tx, key)
                .await
                .map_err(database)?
                .map(|row| row.attribution().map_err(accounting))
                .transpose()?;
            tx.commit().await.map_err(database)?;
            Ok(attribution)
        })
    }

    fn apply<'a>(
        &'a self,
        caller: &'a Caller,
        command: LedgerCommand,
    ) -> Pin<Box<dyn Future<Output = Result<LedgerReceipt, LedgerError>> + Send + 'a>> {
        Box::pin(async move {
            let principal = self.inventory_principal(caller).await?;
            let mut tx = self.pool.begin().await.map_err(database)?;
            print_usage::lock(&mut tx).await.map_err(database)?;
            check_history(&mut tx).await?;
            let id = Uuid::from(command.id);
            let intent = intent(command.action);
            let receipt = match repeat(&mut tx, principal, id, &intent).await? {
                Some(receipt) => receipt,
                None => {
                    let receipt = apply(&mut tx, command.action).await?;
                    store(&mut tx, principal, id, intent, receipt).await?;
                    receipt
                }
            };
            tx.commit().await.map_err(database)?;
            Ok(receipt)
        })
    }
}

impl Owner {
    async fn inventory_principal(&self, caller: &Caller) -> Result<Uuid, LedgerError> {
        match self
            .identity
            .authorize(caller, Action::MaintainInventory)
            .await?
        {
            Admission::Profile(profile) => Ok(profile.into()),
            Admission::Guest => Err(IdentityError::Forbidden.into()),
        }
    }
}

async fn check_history(tx: &mut Change<'_>) -> Result<(), LedgerError> {
    let verified = print_usage::history_verified(tx)
        .await
        .map_err(history_unverifiable)?;
    if verified {
        Ok(())
    } else {
        Err(LedgerError::HistoryUnverifiable)
    }
}

fn intent(action: LedgerAction) -> Value {
    match action {
        LedgerAction::Resolve(resolve) => json!({
            "resolve": [Uuid::from(resolve.key.source), Uuid::from(resolve.key.fact),
                Uuid::from(resolve.expected), Uuid::from(resolve.spool)]
        }),
        LedgerAction::Replace(replace) => json!({
            "from": Uuid::from(replace.from), "to": Uuid::from(replace.replacement),
            "carry": replace.carry_usage == CarryUsage::Carry
        }),
    }
}

async fn apply(tx: &mut Change<'_>, action: LedgerAction) -> Result<LedgerReceipt, LedgerError> {
    match action {
        LedgerAction::Resolve(resolve) => {
            let row = print_usage::find(&mut **tx, resolve.key)
                .await
                .map_err(database)?
                .ok_or(LedgerError::Missing)?;
            row.attribution()
                .map_err(accounting)?
                .check_resolution(resolve)?;
            let assigned = print_usage::resolve(tx, resolve.key, &row, resolve.spool.into())
                .await
                .map_err(accounting)?;
            let Mapping::Assigned(charge) = assigned.mapping else {
                return Err(LedgerError::Refused);
            };
            Ok(LedgerReceipt::Resolved {
                key: resolve.key,
                revision: assigned.revision,
                charge,
            })
        }
        LedgerAction::Replace(replace) => {
            let deducted = deleting::replace(
                tx,
                replace.from.into(),
                replace.replacement.into(),
                replace.carry_usage == CarryUsage::Carry,
            )
            .await
            .map_err(|failure| match failure {
                Failure::Database(error) => database(error),
                Failure::NotFound(_) => LedgerError::Missing,
                _ => LedgerError::Refused,
            })?;
            Ok(LedgerReceipt::Replaced {
                from: replace.from,
                replacement: replace.replacement,
                deducted: print_usage::mass(deducted).map_err(accounting)?,
            })
        }
    }
}

async fn repeat(
    tx: &mut Change<'_>,
    principal: Uuid,
    operation: Uuid,
    intent: &Value,
) -> Result<Option<LedgerReceipt>, LedgerError> {
    let saved: Option<(Uuid, Value, Json<Receipt>)> = sqlx::query_as(
        "select principal, intent, receipt from filament_ledger_receipts where operation = $1",
    )
    .bind(operation)
    .fetch_optional(&mut **tx)
    .await
    .map_err(history_unverifiable)?;
    saved
        .map(|(owner, request, receipt)| {
            if owner == principal && &request == intent {
                receipt.0.decode()
            } else {
                Err(LedgerError::Conflict)
            }
        })
        .transpose()
}

async fn store(
    tx: &mut Change<'_>,
    principal: Uuid,
    operation: Uuid,
    intent: Value,
    receipt: LedgerReceipt,
) -> Result<(), LedgerError> {
    sqlx::query("insert into filament_ledger_receipts (operation, principal, intent, receipt) values ($1, $2, $3, $4)")
        .bind(operation).bind(principal).bind(intent).bind(Json(Receipt::from(receipt)))
        .execute(&mut **tx).await.map_err(database)?;
    Ok(())
}

#[derive(Serialize, Deserialize)]
enum Receipt {
    Resolved {
        source: Uuid,
        fact: Uuid,
        revision: Uuid,
        spool: Uuid,
        basis: NonZeroU64,
        reported: Option<u64>,
        deducted: u64,
    },
    Replaced {
        from: Uuid,
        replacement: Uuid,
        deducted: u64,
    },
}

impl Receipt {
    fn decode(self) -> Result<LedgerReceipt, LedgerError> {
        Ok(match self {
            Self::Resolved {
                source,
                fact,
                revision,
                spool,
                basis,
                reported,
                deducted,
            } => LedgerReceipt::Resolved {
                key: UsageKey {
                    source: source.into(),
                    fact: fact.into(),
                },
                revision: revision.into(),
                charge: Charge::new(spool.into(), basis, reported.map(Mass), Mass(deducted))
                    .map_err(history_unverifiable)?,
            },
            Self::Replaced {
                from,
                replacement,
                deducted,
            } => LedgerReceipt::Replaced {
                from: from.into(),
                replacement: replacement.into(),
                deducted: Mass(deducted),
            },
        })
    }
}

impl From<LedgerReceipt> for Receipt {
    fn from(receipt: LedgerReceipt) -> Self {
        match receipt {
            LedgerReceipt::Resolved {
                key,
                revision,
                charge,
            } => Self::Resolved {
                source: key.source.into(),
                fact: key.fact.into(),
                revision: revision.into(),
                spool: charge.spool().into(),
                basis: charge.original_net_milligrams(),
                reported: charge.reported().map(|mass| mass.0),
                deducted: charge.deducted().0,
            },
            LedgerReceipt::Replaced {
                from,
                replacement,
                deducted,
            } => Self::Replaced {
                from: from.into(),
                replacement: replacement.into(),
                deducted: deducted.0,
            },
        }
    }
}

fn database(error: sqlx::Error) -> LedgerError {
    tracing::warn!(%error, "Filament ledger database failure");
    LedgerError::Unavailable
}

fn history_unverifiable(error: impl Display) -> LedgerError {
    tracing::warn!(%error, "Filament could not verify its ledger history");
    LedgerError::HistoryUnverifiable
}

fn accounting(error: CatchUpError) -> LedgerError {
    match error {
        CatchUpError::Store(error) => database(error),
        _ => LedgerError::Conflict,
    }
}
