//! Changing a spool after it is added (#123 step 5.3): editing its details, weighing it, finishing
//! with it, and the reusable spools a refill can go on. Each change is checked here before the
//! filament service stores it and writes it into the spool's history.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;

use crate::spool::Price;
use crate::spool::Refusal;
use crate::spool::filled;
use crate::spool::grams;
use crate::spool::price;

/// The Edit spool dialog as it is sent. Every field is sent, so a blank one clears it. How the
/// spool was bought is not here: it never changes.
#[derive(Debug, Clone, Deserialize)]
pub struct SpoolEdit {
    pub starting_weight_grams: Decimal,
    /// The empty weight of the spool it came on. Only a spool that is still on its own spool has
    /// one to change.
    pub empty_spool_weight_grams: Option<Decimal>,
    pub bought_on: Option<NaiveDate>,
    pub seller: Option<String>,
    /// The order number the seller gave.
    pub order_number: Option<String>,
    pub price: Option<Decimal>,
    pub currency: Option<String>,
    pub lot: Option<String>,
    pub notes: Option<String>,
}

/// An edit that met the rules, with blank text left out.
#[derive(Debug, Clone, PartialEq)]
pub struct CheckedEdit {
    pub starting_weight_grams: Decimal,
    pub empty_spool_weight_grams: Option<Decimal>,
    pub bought_on: Option<NaiveDate>,
    pub seller: Option<String>,
    pub order_number: Option<String>,
    pub price: Option<Price>,
    pub lot: Option<String>,
    pub notes: Option<String>,
}

impl SpoolEdit {
    pub fn check(self) -> Result<CheckedEdit, Refusal> {
        let starting_weight_grams = grams(self.starting_weight_grams);
        if starting_weight_grams <= Decimal::ZERO {
            return Err(Refusal::StartingWeight);
        }
        if self
            .empty_spool_weight_grams
            .is_some_and(|weight| weight < Decimal::ZERO)
        {
            return Err(Refusal::EmptySpoolWeight);
        }
        Ok(CheckedEdit {
            starting_weight_grams,
            empty_spool_weight_grams: self.empty_spool_weight_grams.map(grams),
            bought_on: self.bought_on,
            seller: filled(self.seller),
            order_number: filled(self.order_number),
            price: price(self.price, filled(self.currency))?,
            lot: filled(self.lot),
            notes: filled(self.notes),
        })
    }
}

/// A weighing: either what the scale reads with the holder on, or what is left. Exactly one.
#[derive(Debug, Clone, Deserialize)]
pub struct Weighing {
    pub scale_grams: Option<Decimal>,
    pub remaining_grams: Option<Decimal>,
}

/// Why a weighing was refused, in words the app can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WeighingRefusal {
    /// Neither or both readings were sent.
    OneReading,
    Negative,
    /// The scale reads less than the holder weighs empty.
    BelowHolder(Decimal),
}

impl WeighingRefusal {
    pub fn message(&self) -> String {
        match self {
            Self::OneReading => "Give the scale reading or what is left, not both.".to_string(),
            Self::Negative => "A weight cannot be below 0 g.".to_string(),
            Self::BelowHolder(empty) => format!(
                "The scale reads less than the empty spool ({} g). Check the reading.",
                empty.normalize()
            ),
        }
    }
}

impl Weighing {
    /// The filament left, given the empty weight of what it sits on (0 for a refill with no
    /// holder, whose scale reading is filament only).
    pub fn remaining(&self, holder_grams: Decimal) -> Result<Decimal, WeighingRefusal> {
        match (self.scale_grams, self.remaining_grams) {
            (Some(scale), None) => {
                if scale < Decimal::ZERO {
                    return Err(WeighingRefusal::Negative);
                }
                let scale = grams(scale);
                if scale < holder_grams {
                    return Err(WeighingRefusal::BelowHolder(holder_grams));
                }
                Ok(scale - holder_grams)
            }
            (None, Some(remaining)) if remaining < Decimal::ZERO => Err(WeighingRefusal::Negative),
            (None, Some(remaining)) => Ok(grams(remaining)),
            _ => Err(WeighingRefusal::OneReading),
        }
    }
}

/// Why a spool left with filament still on it. A spool that ran out needs no reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArchiveReason {
    GivenAway,
    Damaged,
    Other,
}

impl ArchiveReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GivenAway => "given_away",
            Self::Damaged => "damaged",
            Self::Other => "other",
        }
    }
}

/// A reusable spool type: a name and an empty weight, used for weighing a refill on it.
#[derive(Debug, Clone, Deserialize)]
pub struct NewReusableSpool {
    pub name: String,
    pub empty_weight_grams: Decimal,
}

impl NewReusableSpool {
    /// The trimmed name and the weight at the scale it is stored at, or the words to show.
    pub fn check(self) -> Result<(String, Decimal), String> {
        let name = filled(Some(self.name)).ok_or("Give the reusable spool a name.")?;
        if self.empty_weight_grams < Decimal::ZERO {
            return Err("The empty weight cannot be below 0 g.".to_string());
        }
        Ok((name, grams(self.empty_weight_grams)))
    }
}
