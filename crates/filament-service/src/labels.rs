//! Catalog and library labels over HTTP (ADR 0017). Each address names the label and its file
//! type, such as `/api/filament/labels/spools/12.png`; the query names the choices, and
//! `download` asks the browser to save the file instead of showing it.

use axum::Router;
use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::get;
use filament::label::Choices;
use filament::label::Format;
use filament::label::Label;
use filament::label::Rgb;
use filament::label::Slot;
use filament::label::render;
use serde::Deserialize;

use crate::AppState;
use crate::Failure;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/labels/colors/{file}", get(color))
        .route("/api/filament/labels/spools/{file}", get(spool))
}

/// The choices in a label's address. Any that is left out keeps the label's default.
#[derive(Debug, Default, Deserialize)]
pub struct Picks {
    rgb: Option<String>,
    slot1: Option<String>,
    slot2: Option<String>,
    slot3: Option<String>,
    slot4: Option<String>,
    download: Option<String>,
}

impl Picks {
    /// The choices over `defaults`. `net` is a choice only when `net_allowed`.
    fn choices(&self, defaults: Choices, net_allowed: bool) -> Result<Choices, Failure> {
        let refuse = |what: &str| Failure::Unreadable(StatusCode::BAD_REQUEST, what.to_string());
        let rgb = match &self.rgb {
            Some(text) => Rgb::parse(text).ok_or_else(|| refuse("rgb must be hex, rgb or none"))?,
            None => defaults.rgb,
        };
        let mut slots = defaults.slots;
        let picked = [&self.slot1, &self.slot2, &self.slot3, &self.slot4];
        for (slot, pick) in slots.iter_mut().zip(picked) {
            let Some(text) = pick else { continue };
            *slot = Slot::parse(text)
                .filter(|slot| net_allowed || *slot != Slot::Net)
                .ok_or_else(|| refuse(&format!("{text} is not a slot this label can show")))?;
        }
        Ok(Choices { rgb, slots })
    }
}

/// `12.png` → `("12", Png)`; `None` for an unknown file type.
fn split(file: &str) -> Option<(&str, Format)> {
    let (name, extension) = file.rsplit_once('.')?;
    Some((name, Format::parse(extension)?))
}

async fn color(
    State(state): State<AppState>,
    Path(file): Path<String>,
    Query(picks): Query<Picks>,
) -> Result<Response, Failure> {
    let missing = || Failure::NotFound("No catalog color has that label.".into());
    let (id, format) = split(&file).ok_or_else(missing)?;
    let (filament, color) = state.catalog.color(id).ok_or_else(missing)?;
    let choices = picks.choices(Choices::COLOR, false)?;
    let link = format!("{}/filament/catalog/colors/{}", state.public_url, color.id);
    let label = Label::for_color(filament, color, choices, link);
    let name = format!("{} {} {}", filament.brand.name, filament.name, color.name);
    Ok(answer(&label, format, &name, picks.download.is_some()))
}

async fn spool(
    State(state): State<AppState>,
    Path(file): Path<String>,
    Query(picks): Query<Picks>,
) -> Result<Response, Failure> {
    let missing = || Failure::NotFound("No spool has that number.".into());
    let (number, format) = split(&file).ok_or_else(missing)?;
    let number: i64 = number.parse().map_err(|_| missing())?;
    let row: Option<(Option<String>, f64)> = sqlx::query_as(
        "select catalog_id::text, remaining_weight_grams::float8 from spools where number = $1",
    )
    .bind(number)
    .fetch_optional(&state.pool)
    .await?;
    let (color_id, remaining_grams) = row.ok_or_else(missing)?;
    let found = color_id.as_deref().and_then(|id| state.catalog.color(id));
    let choices = picks.choices(Choices::SPOOL, true)?;
    // The short link Figma gives the spool, so the QR code stays small.
    let link = format!("{}/filament/s/{number}", state.public_url);
    let label = Label::for_spool(number, found, remaining_grams, choices, link);
    Ok(answer(
        &label,
        format,
        &format!("spool {number}"),
        picks.download.is_some(),
    ))
}

/// The drawn label, named after `name` when it is saved.
fn answer(label: &Label, format: Format, name: &str, download: bool) -> Response {
    let bytes = match render(label, format) {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::error!(%error, "label could not be drawn");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let file = format!("{} label.{}", slug(name), format.extension()).replace(' ', "-");
    let disposition = if download { "attachment" } else { "inline" };
    (
        [
            (header::CONTENT_TYPE, format.content_type().to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("{disposition}; filename=\"{file}\""),
            ),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        bytes,
    )
        .into_response()
}

/// Lower case letters, digits and single dashes, safe in a file name.
fn slug(name: &str) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    words.join("-")
}
