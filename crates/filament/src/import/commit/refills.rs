//! Step 2's refills, chosen: the reusable spool type each refill goes on, by the empty-spool
//! weight the file gives it. A weight left as it is goes on your first type of that weight, else
//! on a new type named for the weight; refills without a weight go on none unless the person
//! chooses one of yours.

use rust_decimal::Decimal;

use super::Holder;
use super::HolderChoice;
use super::RefillChoice;
use super::refused;
use crate::catalog::Error;
use crate::import::ImportedSpool;
use crate::import::plan::Preview;
use crate::import::plan::RefillWeight;
use crate::spool_change::NewReusableSpool;

/// What each weight's refills go on, and the reusable spool types to add.
#[derive(Debug, Default)]
pub(super) struct Holders {
    by_weight: Vec<(Option<Decimal>, Option<Holder>)>,
    pub new: Vec<(String, Decimal)>,
}

impl Holders {
    /// What the refill `spool` goes on.
    pub fn of(&self, spool: &ImportedSpool) -> Option<Holder> {
        let weight = spool
            .empty_spool_weight_grams
            .map(|grams| grams.normalize());
        self.by_weight
            .iter()
            .find(|(known, _)| *known == weight)
            .and_then(|(_, holder)| *holder)
    }
}

/// Refuses a choice for a weight no refill in the file has, a reusable spool type of another
/// weight, and a new type for refills without a weight.
pub(super) fn chosen(preview: &Preview, choices: &[RefillChoice]) -> Result<Holders, Error> {
    check_weights(preview, choices)?;
    let mut holders = Holders::default();
    for refill in &preview.refills {
        let choice = choices.iter().find(|c| weight(c) == refill.empty_grams);
        let holder = holders.holder(refill, choice)?;
        holders.by_weight.push((refill.empty_grams, holder));
    }
    Ok(holders)
}

fn weight(choice: &RefillChoice) -> Option<Decimal> {
    choice.empty_grams.map(|grams| grams.normalize())
}

/// Refuses a choice for a weight no refill in the file has.
fn check_weights(preview: &Preview, choices: &[RefillChoice]) -> Result<(), Error> {
    let weighs = |choice: &&RefillChoice| {
        preview
            .refills
            .iter()
            .any(|refill| refill.empty_grams == weight(choice))
    };
    match choices.iter().find(|choice| !weighs(choice)) {
        Some(choice) => Err(refused(format!(
            "No refill in the file weighs {} empty.",
            grams(weight(choice))
        ))),
        None => Ok(()),
    }
}

impl Holders {
    /// What a weight's refills go on: as chosen, else as preset.
    fn holder(
        &mut self,
        refill: &RefillWeight,
        choice: Option<&RefillChoice>,
    ) -> Result<Option<Holder>, Error> {
        match choice {
            Some(choice) => self.choose(refill, &choice.holder),
            None => Ok(self.preset(refill)),
        }
    }

    fn choose(
        &mut self,
        refill: &RefillWeight,
        choice: &HolderChoice,
    ) -> Result<Option<Holder>, Error> {
        match choice {
            HolderChoice::Yours { reusable_spool_id } => refill
                .reusable_spools
                .iter()
                .find(|yours| yours.id == *reusable_spool_id)
                .map(|yours| Some(Holder::Yours(yours.id)))
                .ok_or_else(|| {
                    refused(format!(
                        "That reusable spool type does not weigh {} empty.",
                        grams(refill.empty_grams)
                    ))
                }),
            HolderChoice::New { name } => self.add(name, refill.empty_grams).map(Some),
        }
    }

    fn preset(&mut self, refill: &RefillWeight) -> Option<Holder> {
        match (refill.reusable_spools.first(), refill.empty_grams) {
            (Some(yours), _) => Some(Holder::Yours(yours.id)),
            (None, Some(weight)) => {
                let name = format!("Reusable spool {} g", weight);
                self.new.push((name, weight));
                Some(Holder::New(self.new.len() - 1))
            }
            (None, None) => None,
        }
    }

    fn add(&mut self, name: &str, weight: Option<Decimal>) -> Result<Holder, Error> {
        let weight = weight.ok_or_else(|| {
            refused("Refills without an empty spool weight go on a reusable spool type you have.")
        })?;
        let checked = NewReusableSpool {
            name: name.to_string(),
            empty_weight_grams: weight,
        }
        .check()
        .map_err(refused)?;
        self.new.push(checked);
        Ok(Holder::New(self.new.len() - 1))
    }
}

/// A weight as the refusals write it.
fn grams(weight: Option<Decimal>) -> String {
    weight.map_or_else(|| "nothing".to_string(), |weight| format!("{weight} g"))
}
