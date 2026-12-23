//! Each imported spool's copy of its filament and color, as Add a spool and Add a custom spool
//! make one, with the file's values as the spool's own, and its starting weight.

use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use uuid::Uuid;

use super::filaments::Of;
use super::refused;
use super::values;
use crate::catalog::Catalog;
use crate::catalog::Error;
use crate::details::Details;
use crate::details::Edits;
use crate::details::SCHEMA;
use crate::details::SizeKey;
use crate::details::guess_size;
use crate::import::ImportedSpool;
use crate::spool::grams;

/// A spool's diameter when neither the file nor the catalog gives one, in millimeters.
const USUAL_DIAMETER: f64 = 1.75;

/// The starting weight when neither the file nor the catalog gives one: a 1 kg spool.
const USUAL_WEIGHT: Decimal = Decimal::ONE_THOUSAND;

/// A spool's copy, its own values, and its starting weight.
pub(super) struct Made {
    pub catalog_id: Option<Uuid>,
    pub details: Details,
    pub edits: Edits,
    pub starting: Decimal,
}

pub(super) fn made(
    catalog: &Catalog,
    of: &Of,
    spool: &ImportedSpool,
    refill: bool,
) -> Result<Made, Error> {
    match of {
        Of::Color(id) => linked(catalog, id, spool, refill),
        Of::Custom(filament) => custom(catalog, filament.as_deref(), spool, refill),
    }
}

/// A spool linked to the catalog color `id`, in the size of its starting weight, with the file's
/// values that differ from the catalog's as its own.
fn linked(catalog: &Catalog, id: &str, spool: &ImportedSpool, refill: bool) -> Result<Made, Error> {
    let (filament, color) = catalog
        .color(id)?
        .ok_or_else(|| refused(format!("The catalog has no color {id}.")))?;
    let sizes = color.sizes.iter().map(|size| (size.weight, size.refill));
    let starting = starting(spool, sizes, refill);
    let key = size(spool, starting, &filament.diameters, refill);
    let size = guess_size(&filament, &color, Some(key), 0.0, refill);
    let mut details = Details::copy(&filament, &color, size, catalog.version());
    details.credit = catalog.credit(&details.sources())?;
    let catalog_id = Uuid::parse_str(&color.id)
        .map_err(|_not_a_uuid| refused(format!("The catalog color {id} cannot be linked.")))?;
    Ok(Made {
        catalog_id: Some(catalog_id),
        edits: values::own(&details, values::of_file(spool)),
        details,
        starting,
    })
}

/// A custom spool: the catalog filament's values, or none, with the file's typed over them.
fn custom(
    catalog: &Catalog,
    filament: Option<&str>,
    spool: &ImportedSpool,
    refill: bool,
) -> Result<Made, Error> {
    let base = start(catalog, filament)?;
    let sizes = base
        .sizes
        .iter()
        .filter_map(|size| Some((size.weight?, size.refill?)));
    let starting = starting(spool, sizes, refill);
    let key = size(spool, starting, &base.filament.diameters, refill);
    let typed = values::custom(&base, spool, filament.is_some());
    let details = base
        .custom(&typed, key)
        .map_err(|words| refused(format!("Spool {}: {words}", spool.source_id)))?;
    Ok(Made {
        catalog_id: None,
        details,
        edits: Edits::default(),
        starting,
    })
}

/// What a custom spool starts from: the catalog filament `id`'s values, or none.
fn start(catalog: &Catalog, id: Option<&str>) -> Result<Details, Error> {
    let Some(id) = id else {
        return Ok(Details {
            schema: SCHEMA,
            ..Details::default()
        });
    };
    let filament = catalog
        .filament(id)?
        .ok_or_else(|| refused(format!("The catalog has no filament {id}.")))?;
    let mut details = Details::of_filament(&filament, catalog.version());
    details.credit = catalog.credit(&details.sources())?;
    Ok(details)
}

/// The file's starting weight, else the smallest of `sizes` (weight and refill) that is a refill
/// when the spool is and holds what is left, else 1 kg; never less than what is left.
fn starting(
    spool: &ImportedSpool,
    sizes: impl Iterator<Item = (f64, bool)>,
    refill: bool,
) -> Decimal {
    let left = spool.remaining_grams.unwrap_or_default();
    let sold = sizes
        .filter(|(_, sold_refill)| *sold_refill == refill)
        .filter_map(|(weight, _)| Decimal::try_from(weight).ok())
        .filter(|weight| *weight >= left)
        .min();
    let given = spool
        .net_weight_grams
        .filter(|grams| *grams > Decimal::ZERO);
    grams(given.or(sold).unwrap_or(USUAL_WEIGHT).max(left))
}

/// The size a spool of `starting` grams is: the file's diameter, else the filament's smallest.
fn size(spool: &ImportedSpool, starting: Decimal, diameters: &[f64], refill: bool) -> SizeKey {
    let diameter = spool
        .diameter_mm
        .and_then(|diameter| diameter.to_f64())
        .or_else(|| diameters.first().copied())
        .unwrap_or(USUAL_DIAMETER);
    SizeKey {
        weight: starting.to_f64().unwrap_or_default(),
        diameter,
        refill,
    }
}
