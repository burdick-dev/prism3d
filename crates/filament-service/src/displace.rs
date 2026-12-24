//! A printer's AMS position or external holder holds one spool: when another is put there, the
//! spool that was there goes to Holding, as it does when the printer reads another tag in that
//! spot. Its home stays, so Return still puts it back on its shelf.

use chrono::{DateTime, Utc};
use filament::place::Destination;
use prism3d_contracts::{
    host::identity_v1::Caller,
    machines::readiness_v1::{PlacementError, PlacementRequirement},
};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::history::Change;
use crate::machines::{HeldPlacement, local_target, rejected, wired};
use crate::moving::spot_text;
use crate::places;
use crate::{AppState, Failure};

mod store;
pub(crate) use store::lock;

/// The Places picker confirms a particular replacement. A move from the spool page or
/// an older client without this field still uses the usual unconditional move.
#[derive(Deserialize)]
pub struct Confirmed<T> {
    #[serde(flatten)]
    pub form: T,
    pub expected: Option<Expected>,
}

#[derive(Deserialize)]
pub struct Expected {
    place: String,
    occupants: Vec<String>,
    /// The printer report the person saw. Remaining percentage alone doesn't change it.
    seen_at: Option<DateTime<Utc>>,
    /// The former holder in a transfer to a manual printer.
    from_place: Option<String>,
}

impl Expected {
    pub async fn check(
        &self,
        change: &mut Change<'_>,
        to: &Destination,
        code: &str,
    ) -> Result<(), Failure> {
        let place = places::known(&mut **change, &self.place).await?;
        lock(change, place).await?;
        if let Some(from) = &self.from_place {
            check_transfer(change, place, code, from).await?;
        }
        let occupants = store::occupants(change, place, to.position).await?;
        if to.place.as_ref() != Some(&self.place) || occupants != self.occupants {
            return Err(Failure::StalePlacementReview(
                "The spool in this position changed. Close the dialog and choose again.",
            ));
        }
        Ok(())
    }

    pub(crate) async fn hold(
        &self,
        state: &AppState,
        caller: Option<&Caller>,
        to: &Destination,
        token: Option<Uuid>,
    ) -> Result<Option<HeldPlacement>, Failure> {
        if state.machines.is_none() && self.requires_machines(token) {
            return Err(Failure::Refused(
                "This move requires a workshop printer.".into(),
            ));
        }
        if to.place.as_ref() != Some(&self.place) {
            return Err(rejected(PlacementError::Changed));
        }
        let selected = local_target(&state.pool, &self.place, to.position).await?;
        let Some(selected) = selected else {
            let machine = self.is_machine_target(state, to.position).await?;
            return if machine || self.requires_machines(token) {
                Err(rejected(PlacementError::TargetMissing))
            } else {
                Ok(None)
            };
        };
        let (machines, caller) = wired(state, caller)?;
        let requirement = if self.from_place.is_some() {
            PlacementRequirement::UnreportedExternal
        } else {
            PlacementRequirement::Unchanged
        };
        machines
            .screen_hold(caller, selected, requirement, token, Some(self.seen_at))
            .await
            .map(Some)
    }

    async fn is_machine_target(
        &self,
        state: &AppState,
        position: Option<i32>,
    ) -> Result<bool, sqlx::Error> {
        store::is_machine_target(&state.pool, &places::normal(&self.place), position).await
    }

    fn requires_machines(&self, token: Option<Uuid>) -> bool {
        self.seen_at.is_some() || self.from_place.is_some() || token.is_some()
    }
}

/// Don't undo a concurrent move or overwrite a sensor reading that has just appeared.
async fn check_transfer(
    change: &mut Change<'_>,
    place: Uuid,
    code: &str,
    from: &str,
) -> Result<(), Failure> {
    let current = store::transfer_candidate(change, place, code, from).await?;
    if current.is_none() {
        return Err(Failure::StalePlacementReview(
            "The spool or holder changed. Choose again.",
        ));
    }
    Ok(())
}

async fn require_holder(change: &mut Change<'_>, place: Uuid) -> Result<(), Failure> {
    let current = store::current_external_holder(change, place).await?;
    if current.is_none() {
        return Err(Failure::Conflict(
            "This holder is no longer on a printer. Choose a current holder.".to_string(),
        ));
    }
    Ok(())
}

/// Sends every spool but `keep` out of the position `position` of the place `place`, of kind
/// `kind`, and records the move in each one's history.
pub(crate) async fn displace(
    change: &mut Change<'_>,
    place: Uuid,
    kind: &str,
    position: Option<i32>,
    keep: Uuid,
) -> Result<(), Failure> {
    if kind != "external" && !(kind == "ams" && position.is_some()) {
        return Ok(());
    }
    lock(change, place).await?;
    if kind == "external" {
        require_holder(change, place).await?;
    }
    let from = spot_text(change, place, None, position).await?;
    store::move_occupants_to_holding(
        change,
        place,
        position,
        keep,
        json!({ "from": from, "to": null }),
    )
    .await?;
    Ok(())
}
