//! Step 2's refills, chosen: the reusable spool type each refill goes on, by the empty-spool
//! weight the file gives it. A weight left as it is goes on your first type of that weight, else
//! on a new type named for the weight; refills without a weight go on none unless the person
//! chooses one of yours, of any weight. Each refill keeps the holder of the weight the file
//! gives it, even when a value that differs changes its empty weight.

use std::collections::HashMap;

use rust_decimal::Decimal;

use super::Holder;
use super::HolderChoice;
use super::RefillChoice;
use super::refused;
use crate::catalog::Error;
use crate::import::ImportedSpool;
use crate::import::plan::Preview;
use crate::import::plan::RefillWeight;
use crate::import::plan::ReusableSpool;
use crate::spool_change::NewReusableSpool;

/// What each refill goes on, by its id in the file, and the reusable spool types to add.
#[derive(Debug, Default)]
pub(super) struct Holders {
    by_spool: HashMap<String, Option<Holder>>,
    pub new: Vec<(String, Decimal)>,
}

impl Holders {
    /// What the refill `spool` goes on.
    pub fn of(&self, spool: &ImportedSpool) -> Option<Holder> {
        self.by_spool.get(&spool.source_id).copied().flatten()
    }
}

/// Refuses a choice for a weight no refill in the file has, a reusable spool type of another
/// weight, and a new type for refills without a weight.
pub(super) fn chosen(
    preview: &Preview,
    choices: &[RefillChoice],
    yours: &[ReusableSpool],
) -> Result<Holders, Error> {
    check_weights(preview, choices)?;
    let mut holders = Holders::default();
    for refill in &preview.refills {
        let choice = choices.iter().find(|c| weight(c) == refill.empty_grams);
        let holder = holders.holder(refill, choice, yours)?;
        let refills = refill.source_ids.iter().map(|id| (id.clone(), holder));
        holders.by_spool.extend(refills);
    }
    Ok(holders)
}

/// The types a weight's refills can go on: yours of that weight, or any of yours when the file
/// gives no weight.
fn candidates<'a>(refill: &'a RefillWeight, yours: &'a [ReusableSpool]) -> &'a [ReusableSpool] {
    match refill.empty_grams {
        Some(_) => &refill.reusable_spools,
        None => yours,
    }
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
        yours: &[ReusableSpool],
    ) -> Result<Option<Holder>, Error> {
        match choice {
            Some(choice) => self.choose(refill, &choice.holder, yours),
            None => self.preset(refill),
        }
    }

    fn choose(
        &mut self,
        refill: &RefillWeight,
        choice: &HolderChoice,
        yours: &[ReusableSpool],
    ) -> Result<Option<Holder>, Error> {
        match choice {
            HolderChoice::Yours { reusable_spool_id } => candidates(refill, yours)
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

    /// Your first type of the weight, else a new one named for it, checked as any new one is.
    fn preset(&mut self, refill: &RefillWeight) -> Result<Option<Holder>, Error> {
        match (refill.reusable_spools.first(), refill.empty_grams) {
            (Some(yours), _) => Ok(Some(Holder::Yours(yours.id))),
            (None, Some(weight)) => self
                .add(&format!("Reusable spool {weight} g"), Some(weight))
                .map(Some),
            (None, None) => Ok(None),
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
