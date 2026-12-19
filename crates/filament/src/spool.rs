//! Adding spools (#10): what a person fills in on Add a spool, and the rules it must meet before
//! the filament service stores it.

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde::Serialize;
use uuid::Uuid;

use crate::details::Edits;
use crate::details::SizeKey;
use crate::spool_code::SpoolCode;

mod on_order;
mod to_choose;

pub use to_choose::MOST_CANDIDATES;
pub use to_choose::ToChoose;
use to_choose::of;

/// The most spools one Add a spool makes. Each gets its own code and label.
pub const MOST_AT_ONCE: u32 = 50;

/// How the filament was bought. It is set when the spool is added and never changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BoughtAs {
    Spool,
    Cardboard,
    Refill,
}

impl BoughtAs {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Spool => "spool",
            Self::Cardboard => "cardboard",
            Self::Refill => "refill",
        }
    }
}

/// The Add a spool form as it is sent.
#[derive(Debug, Clone, Deserialize)]
pub struct NewSpools {
    /// A color from the catalog, for a spool linked to it.
    #[serde(default)]
    pub color_id: Option<Uuid>,
    /// The values of a custom spool, one the catalog does not have, in place of a color.
    #[serde(default)]
    pub custom: Option<Custom>,
    /// A filament still to be chosen, in place of a color, such as an invoice line no catalog
    /// color matched.
    #[serde(default)]
    pub to_choose: Option<ToChoose>,
    /// Add another like this: the spool whose own values the new spools of a catalog color keep.
    /// A custom spool starts from that spool instead.
    #[serde(default)]
    pub like: Option<SpoolCode>,
    /// How many identical spools to add. Signed, so a count below 1 reaches `check` and is
    /// refused in words rather than by the JSON parser.
    #[serde(default = "one")]
    pub count: i64,
    /// Grams of filament when new.
    pub starting_weight_grams: Decimal,
    pub bought_as: BoughtAs,
    /// The empty weight of its own spool, from the catalog unless the person changed it.
    pub empty_spool_weight_grams: Option<Decimal>,
    /// The code of the place it goes in.
    pub place: Option<String>,
    /// Its position in that place, when the place is an AMS, such as for a spool added from an
    /// AMS slot.
    pub position: Option<i32>,
    /// The price of one spool.
    pub price: Option<Decimal>,
    /// ISO 4217, such as `USD`.
    pub currency: Option<String>,
    pub seller: Option<String>,
    /// The order number the seller gave.
    pub order_number: Option<String>,
    pub bought_on: Option<NaiveDate>,
    pub lot: Option<String>,
    /// An NFC tag's UID, typed or read by a USB reader. Only for a single spool.
    pub nfc_tag: Option<String>,
    /// The RFID tag a printer read on the spool, when it is added from a printer's slot. Only
    /// for a single spool.
    pub rfid_tag: Option<RfidTag>,
    /// Grams left now, when it is not new, such as a spool added from a printer's slot. A new
    /// spool has its starting weight left.
    pub remaining_weight_grams: Option<Decimal>,
    /// The size of the color it was bought in, as Add a spool lists them. Without one, the size
    /// is found from its starting weight and how it was bought.
    #[serde(default)]
    pub size: Option<SizeKey>,
    /// Anything else about the spool. The app adds it with none; a public API client may send it.
    #[serde(default)]
    pub notes: Option<String>,
    /// Bought but not yet arrived: no place, no tag and nothing used until it is received.
    #[serde(default)]
    pub on_order: bool,
}

/// What a custom spool's values start from: a catalog filament by its id, or one of your spools
/// by its code. Without one they start blank.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    Filament(String),
    Spool(SpoolCode),
}

/// A custom spool as Add a custom spool sends it: where its values start from, and the values
/// typed over them, by the keys edits use, such as `brand` or `color.hex`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Custom {
    #[serde(default)]
    pub from: Option<Start>,
    #[serde(default)]
    pub values: Edits,
}

/// What the spools are: a catalog color they stay linked to, a custom spool, or a filament to be
/// chosen.
#[derive(Debug, Clone, PartialEq)]
pub enum Of {
    Color(Uuid),
    Custom(Custom),
    ToChoose(ToChoose),
}

/// An RFID tag as a printer reports it (#12), with the slot it reports it in. A tag is linked
/// only while the printer reads it in that slot.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RfidTag {
    pub kind: RfidKind,
    pub value: String,
    #[serde(flatten)]
    pub slot: TagSlot,
}

/// A slot a printer reads a tag in: a position of an AMS unit, or an external holder.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TagSlot {
    /// The printer's id in the workshop.
    pub printer: Uuid,
    /// The printer's id for the AMS unit, for a slot in an AMS.
    pub unit_id: Option<i32>,
    /// The slot's number in its AMS unit, from 1.
    pub slot: Option<i32>,
    /// The external holder as the printer service keys it, for an external spool; `external`
    /// when none is named.
    pub holder: Option<String>,
}

/// An RFID tag that met the rules: its value trimmed and in capitals, as printers report it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckedTag {
    pub kind: RfidKind,
    pub value: String,
    pub slot: TagSlot,
}

impl RfidTag {
    /// The tag, or `None` when its value is blank.
    pub fn checked(self) -> Option<CheckedTag> {
        let value = filled(Some(self.value))?.to_ascii_uppercase();
        Some(CheckedTag {
            kind: self.kind,
            value,
            slot: self.slot,
        })
    }
}

/// Each maker's RFID tags are their own kind. Only Bambu Lab's are read so far.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RfidKind {
    BambuRfid,
}

impl RfidKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BambuRfid => "bambu_rfid",
        }
    }
}

fn one() -> i64 {
    1
}

/// A form that met the rules, with blank text left out.
#[derive(Debug, Clone, PartialEq)]
pub struct Checked {
    pub of: Of,
    pub count: u32,
    pub starting_weight_grams: Decimal,
    pub bought_as: BoughtAs,
    pub own_spool_weight_grams: Option<Decimal>,
    pub place: Option<String>,
    pub position: Option<i32>,
    pub price: Option<Price>,
    pub seller: Option<String>,
    pub order_number: Option<String>,
    pub bought_on: Option<NaiveDate>,
    pub lot: Option<String>,
    pub nfc_tag: Option<String>,
    pub rfid_tag: Option<CheckedTag>,
    /// Grams left now; the starting weight for a new spool.
    pub remaining_weight_grams: Decimal,
    pub size: Option<SizeKey>,
    /// The spool whose own values the new spools keep.
    pub like: Option<SpoolCode>,
    pub notes: Option<String>,
    pub on_order: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Price {
    pub amount: Decimal,
    pub currency: String,
}

/// Why a form was refused, in words the app can show next to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    Of,
    Count,
    StartingWeight,
    EmptySpoolWeight,
    RefillHasNoSpool,
    Price,
    Currency,
    PriceWithoutCurrency,
    TagForManySpools,
    RemainingWeight,
    Size,
    ToChoose,
    OnOrder,
}

impl Refusal {
    pub fn message(&self) -> String {
        match self {
            Self::Of => "Choose a color from the catalog, or add a custom spool.".to_string(),
            Self::Count => format!("Add between 1 and {MOST_AT_ONCE} spools at a time."),
            Self::StartingWeight => "The starting weight must be more than 0 g.".to_string(),
            Self::EmptySpoolWeight => "The empty spool weight cannot be below 0 g.".to_string(),
            Self::RefillHasNoSpool => {
                "A refill has no spool of its own, so it has no empty spool weight.".to_string()
            }
            Self::Price => "The price cannot be below 0.".to_string(),
            Self::Currency => "The currency must be a three-letter code, such as USD.".to_string(),
            Self::PriceWithoutCurrency => {
                "A price needs a currency, and a currency a price.".to_string()
            }
            Self::TagForManySpools => {
                "A tag belongs to one spool. Add the spools one at a time to tag them.".to_string()
            }
            Self::RemainingWeight => {
                "What is left must be more than 0 g and no more than the starting weight."
                    .to_string()
            }
            Self::Size => "A size needs a weight and a diameter above 0, and is a refill size \
                           only for a refill."
                .to_string(),
            Self::OnOrder => {
                "A spool on order has no place, tag or use until it is received.".to_string()
            }
            Self::ToChoose => format!(
                "A filament to be chosen needs the name it was sold as, and at most \
                 {MOST_CANDIDATES} likely matches."
            ),
        }
    }
}

impl NewSpools {
    /// Checks the form at the scale it is stored at, so a weight that rounds to 0 g is refused
    /// rather than saved as 0.
    pub fn check(self) -> Result<Checked, Refusal> {
        self.check_on_order()?;
        let of = of(
            self.color_id,
            self.custom,
            self.to_choose,
            self.like.is_some(),
        )?;
        let count = u32::try_from(self.count)
            .ok()
            .filter(|count| (1..=MOST_AT_ONCE).contains(count))
            .ok_or(Refusal::Count)?;
        let starting_weight_grams = grams(self.starting_weight_grams);
        if starting_weight_grams <= Decimal::ZERO {
            return Err(Refusal::StartingWeight);
        }
        // Below 0 is refused before rounding, so a weight just below 0 is not kept as 0.
        if self
            .empty_spool_weight_grams
            .is_some_and(|weight| weight < Decimal::ZERO)
        {
            return Err(Refusal::EmptySpoolWeight);
        }
        let own_spool_weight_grams = self.empty_spool_weight_grams.map(grams);
        if self.bought_as == BoughtAs::Refill && own_spool_weight_grams.is_some() {
            return Err(Refusal::RefillHasNoSpool);
        }
        // A size the catalog lacks is kept, so it is checked here rather than against the catalog.
        if self.size.is_some_and(|size| {
            !(size.weight > 0.0 && size.diameter > 0.0)
                || size.refill != (self.bought_as == BoughtAs::Refill)
        }) {
            return Err(Refusal::Size);
        }
        let nfc_tag = filled(self.nfc_tag);
        let rfid_tag = self.rfid_tag.and_then(RfidTag::checked);
        if (nfc_tag.is_some() || rfid_tag.is_some()) && count > 1 {
            return Err(Refusal::TagForManySpools);
        }
        // A spool with nothing left is used up, so it is never added: weighing one to 0 g
        // archives it and releases its tags.
        let remaining_weight_grams = self
            .remaining_weight_grams
            .map_or(starting_weight_grams, grams);
        if remaining_weight_grams <= Decimal::ZERO || remaining_weight_grams > starting_weight_grams
        {
            return Err(Refusal::RemainingWeight);
        }
        Ok(Checked {
            of,
            count,
            starting_weight_grams,
            bought_as: self.bought_as,
            own_spool_weight_grams,
            place: self.place,
            position: self.position,
            price: price(self.price, filled(self.currency))?,
            seller: filled(self.seller),
            order_number: filled(self.order_number),
            bought_on: self.bought_on,
            lot: filled(self.lot),
            notes: filled(self.notes),
            nfc_tag,
            rfid_tag,
            remaining_weight_grams,
            size: self.size,
            like: self.like,
            on_order: self.on_order,
        })
    }
}

/// A price and its currency, both or neither, at the cent it is stored at.
pub fn price(amount: Option<Decimal>, currency: Option<String>) -> Result<Option<Price>, Refusal> {
    match (amount, currency) {
        (None, None) => Ok(None),
        (Some(amount), Some(currency)) => {
            // The sign is checked before rounding to the cent it is stored at, so a price just
            // below 0 is refused rather than kept as free.
            if amount < Decimal::ZERO {
                return Err(Refusal::Price);
            }
            let amount = amount.round_dp(2);
            let currency = currency.to_ascii_uppercase();
            if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
                return Err(Refusal::Currency);
            }
            Ok(Some(Price { amount, currency }))
        }
        _ => Err(Refusal::PriceWithoutCurrency),
    }
}

/// Weights are stored to the milligram.
pub fn grams(weight: Decimal) -> Decimal {
    weight.round_dp(3)
}

/// Trimmed text, or nothing when it is blank.
pub fn filled(text: Option<String>) -> Option<String> {
    text.map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}
