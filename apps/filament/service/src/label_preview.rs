//! The label a spool will get, before it is added (Figma Add a spool 158:2582, Add a custom spool
//! 298:2778): the library label, drawn from the values the form would store, without the code the
//! spool gets when it is added.
//! It is a preview, so values the form cannot save yet are drawn as they are, never refused.

use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::Response;
use filament::details::Details;
use filament::details::Edits;
use filament::details::hex_color;
use filament::label::Choices;
use filament::label::Label;
use filament::label::render;
use filament::spool::Custom;
use filament::spool_code::SpoolCode;
use serde::Deserialize;

use crate::AppState;
use crate::Failure;
use crate::custom;
use crate::details;
use crate::labels::Picks;
use crate::labels::answer;
use crate::labels::split;

/// The code in the preview's QR link: as long as a spool's, so the QR code is drawn at the size
/// the spool's will be, and with 0, which no code has, so it opens no spool.
const UNDRAWN: &str = "00000";

/// What the label is of, as Add a spool's query names it: a catalog `color`, with the edits of
/// the spool `like` names, or a `custom` spool as JSON; the `grams` it starts with; and the id of
/// the `place` it goes in, which is its home when it is a shelf or cabinet.
#[derive(Debug, Default, Deserialize)]
pub struct Of {
    color: Option<String>,
    like: Option<SpoolCode>,
    custom: Option<String>,
    grams: Option<f64>,
    place: Option<String>,
}

/// `GET /api/filament/labels/new/spool.{png|svg|pdf}`.
pub async fn preview(
    State(state): State<AppState>,
    Path(file): Path<String>,
    Query(of): Query<Of>,
    Query(picks): Query<Picks>,
) -> Result<Response, Failure> {
    let missing = || Failure::NotFound("There is no such label.".into());
    let (name, format) = split(&file)
        .filter(|(name, _)| *name == "spool")
        .ok_or_else(missing)?;
    let grams = of.grams.unwrap_or_default();
    let values = values(&state, &of, grams).await?;
    // No home yet, or a place that is not there, prints the dash.
    let home = match of.place.as_deref() {
        Some(code) => match crate::places::id_of(&state.pool, code).await? {
            Some(id) => crate::labels::home_name(&state.pool, id).await?,
            None => None,
        },
        None => None,
    };
    let choices = picks.choices(Choices::SPOOL, true)?;
    let link = format!("{}/filament/s/{UNDRAWN}", state.public_url);
    let label = Label::for_new_spool(values.as_ref(), home.as_deref(), choices, link);
    Ok(answer(move || render(&label, format), format, name, false).await)
}

/// The values the new spool would show, or none when there is nothing to draw them from.
async fn values(state: &AppState, of: &Of, grams: f64) -> Result<Option<Details>, Failure> {
    if let Some(text) = &of.custom {
        let custom: Custom = serde_json::from_str(text).map_err(|_not_a_custom_spool| {
            Failure::Refused("The custom spool could not be read.".into())
        })?;
        let base = custom::start(state, custom.from.as_ref()).await?;
        return Ok(Some(typed(base, &custom.values)));
    }
    let Some(color) = &of.color else {
        return Ok(None);
    };
    let Some(copy) = details::copy(&state.catalog, color, None, grams, false)? else {
        return Ok(None);
    };
    let edits = match &of.like {
        Some(code) => crate::details_edit::edits_of(state, code).await?,
        None => Edits::default(),
    };
    Ok(Some(typed(copy, &edits)))
}

/// `base` with `values` in place, as far as they fit; a hex as the catalog writes it.
fn typed(base: Details, values: &Edits) -> Details {
    let mut details = base
        .effective(values)
        .map_or(base, |effective| effective.details);
    details.color.hex = details
        .color
        .hex
        .as_deref()
        .and_then(|hex| hex_color(hex).ok());
    details
}
