//! Catalog and library labels and place codes, Classic 40 × 30 mm (ADR 0017; Figma 142:2160,
//! 161:2999 and 140:2001).
//!
//! A label is what it says, worked out here from the catalog and the spool, then drawn by
//! [`svg`] on a 320 × 240 grid of 203 dpi printer dots and turned into a file by [`render`]. A
//! place code is a [`PlaceLabel`], turned into a file by [`render_place`].

mod place;
mod render;
mod svg;

pub use place::PlaceLabel;
pub use render::Format;
pub use render::render;
pub use render::render_place;
pub use svg::svg;

use crate::catalog::Color;
use crate::catalog::Filament;
use crate::catalog::Range;
use crate::details::Details;
use crate::details::FilamentDetails;
use crate::details::SizeDetails;

/// Printed where the catalog has no value.
const NONE: &str = "—";

/// What the space beside the color's name shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rgb {
    /// `#5EBDDB`.
    Hex,
    /// `94, 189, 219`.
    Numbers,
    /// Nothing.
    None,
}

impl Rgb {
    /// `hex`, `rgb` or `none`, as the label's address names it.
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "hex" => Some(Self::Hex),
            "rgb" => Some(Self::Numbers),
            "none" => Some(Self::None),
            _ => None,
        }
    }
}

/// What one of the four slots shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Nozzle,
    Bed,
    Dry,
    Td,
    Fan,
    Chamber,
    MaxFlow,
    Density,
    /// The filament left on the spool. Only a library label has it.
    Net,
    /// Nothing: the slot is left blank.
    Empty,
}

impl Slot {
    /// A slot as the label's address names it, such as `nozzle` or `max_flow`.
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "nozzle" => Self::Nozzle,
            "bed" => Self::Bed,
            "dry" => Self::Dry,
            "td" => Self::Td,
            "fan" => Self::Fan,
            "chamber" => Self::Chamber,
            "max_flow" => Self::MaxFlow,
            "density" => Self::Density,
            "net" => Self::Net,
            "empty" => Self::Empty,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Nozzle => "Nozzle",
            Self::Bed => "Bed",
            Self::Dry => "Dry",
            Self::Td => "TD",
            Self::Fan => "Fan",
            Self::Chamber => "Chamber",
            Self::MaxFlow => "Max flow",
            Self::Density => "Density",
            Self::Net => "Net",
            Self::Empty => "",
        }
    }
}

/// What a person picked for a label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choices {
    pub rgb: Rgb,
    pub slots: [Slot; 4],
}

impl Choices {
    /// A library label's defaults in Figma: Nozzle, Bed, Dry and Net, with the hex.
    pub const SPOOL: Self = Self {
        rgb: Rgb::Hex,
        slots: [Slot::Nozzle, Slot::Bed, Slot::Dry, Slot::Net],
    };
    /// A catalog label's defaults in Figma: Nozzle, Bed, Dry and TD, with the hex.
    pub const COLOR: Self = Self {
        rgb: Rgb::Hex,
        slots: [Slot::Nozzle, Slot::Bed, Slot::Dry, Slot::Td],
    };
}

/// Everything printed on one label.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    /// The brand, in capitals.
    pub brand: String,
    /// `#12` on a library label; nothing on a catalog label.
    pub number: Option<String>,
    /// The material and the filament's name, such as `PLA · Basic PLA`.
    pub material: String,
    pub color: String,
    /// The hex or RGB numbers, as chosen.
    pub rgb: Option<String>,
    /// Each slot's name and value.
    pub slots: [(String, String); 4],
    /// The page the QR code opens.
    pub link: String,
}

impl Label {
    /// A catalog label for `color` of `filament`, whose QR code opens `link`.
    pub fn for_color(filament: &Filament, color: &Color, choices: Choices, link: String) -> Self {
        let details = Details::copy(filament, color, SizeDetails::default(), None);
        Self::new(Some(&details), None, None, choices, link)
    }

    /// A library label for spool `number`, from the spool's own values, or without them when it
    /// has none, with `remaining_grams` left on it, whose QR code opens `link`.
    pub fn for_spool(
        number: i64,
        details: Option<&Details>,
        remaining_grams: f64,
        choices: Choices,
        link: String,
    ) -> Self {
        Self::new(details, Some(number), Some(remaining_grams), choices, link)
    }

    fn new(
        details: Option<&Details>,
        number: Option<i64>,
        remaining_grams: Option<f64>,
        choices: Choices,
        link: String,
    ) -> Self {
        let filament = details.map(|details| &details.filament);
        let color = details.map(|details| &details.color);
        let slots = choices.slots.map(|slot| {
            let value = match slot {
                Slot::Empty => String::new(),
                Slot::Net => remaining_grams.map_or_else(|| NONE.into(), net),
                Slot::Td => figure(color.and_then(|color| color.transmission_distance), ""),
                _ => filament.map_or_else(|| NONE.into(), |filament| setting(filament, slot)),
            };
            (slot.name().to_string(), value)
        });
        Self {
            brand: details
                .map(|details| details.brand.to_uppercase())
                .unwrap_or_default(),
            number: number.map(|number| format!("#{number}")),
            material: filament
                .map(|f| format!("{} · {}", f.material, f.name))
                .unwrap_or_default(),
            color: color.map_or_else(|| "No catalog color".into(), |color| color.name.clone()),
            rgb: color.and_then(|color| rgb(color.hex.as_deref(), choices.rgb)),
            slots,
            link,
        }
    }
}

/// A filament setting as the label prints it: `190–230 °C`, `55 °C · 6 h`, `21 mm³/s`.
fn setting(filament: &FilamentDetails, slot: Slot) -> String {
    match slot {
        Slot::Nozzle => range(filament.nozzle.as_ref(), "°C"),
        Slot::Bed => range(filament.bed.as_ref(), "°C"),
        Slot::Chamber => range(filament.chamber.as_ref(), "°C"),
        Slot::Fan => range(filament.fan.as_ref(), "%"),
        Slot::Dry => {
            let dry = filament.drying.as_ref();
            let parts: Vec<String> = [
                dry.and_then(|dry| dry.temperature)
                    .map(|t| format!("{t} °C")),
                dry.and_then(|dry| dry.hours).map(|h| format!("{h} h")),
            ]
            .into_iter()
            .flatten()
            .collect();
            if parts.is_empty() {
                NONE.into()
            } else {
                parts.join(" · ")
            }
        }
        Slot::MaxFlow => figure(filament.max_flow, " mm³/s"),
        Slot::Density => figure(filament.density, " g/cm³"),
        Slot::Td | Slot::Net | Slot::Empty => NONE.into(),
    }
}

/// `190–230 °C`, `230 °C` when both ends agree, or a dash.
fn range(range: Option<&Range>, unit: &str) -> String {
    let ends: Vec<f64> = range
        .map(|range| [range.min, range.max].into_iter().flatten().collect())
        .unwrap_or_default();
    match ends.as_slice() {
        [] => NONE.into(),
        [low, high] if low != high => format!("{low}–{high} {unit}"),
        [one, ..] => format!("{one} {unit}"),
    }
}

/// A number with its unit, or a dash.
fn figure(value: Option<f64>, unit: &str) -> String {
    value.map_or_else(|| NONE.into(), |value| format!("{value}{unit}"))
}

/// `640 g` below a kilogram, `1 kg` or `1.25 kg` from one up.
fn net(grams: f64) -> String {
    if grams < 1000.0 {
        return format!("{} g", grams.round());
    }
    let kilograms = (grams / 10.0).round() / 100.0;
    format!("{kilograms} kg")
}

/// The hex as `#5EBDDB` or `94, 189, 219`, or nothing.
fn rgb(hex: Option<&str>, choice: Rgb) -> Option<String> {
    let hex = hex?.trim_start_matches('#');
    let channel = |at: usize| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok();
    let channels = [channel(0)?, channel(2)?, channel(4)?];
    match choice {
        Rgb::Hex => Some(format!("#{}", hex[..6].to_ascii_uppercase())),
        Rgb::Numbers => Some(format!("{}, {}, {}", channels[0], channels[1], channels[2])),
        Rgb::None => None,
    }
}
