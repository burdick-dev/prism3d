//! Catalog and library labels and place codes over HTTP (ADR 0017). Each address names the label
//! and its file type, such as `/api/filament/labels/spools/K7Q2M.png`; the query names the choices,
//! and `download` asks the browser to save the file instead of showing it.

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
use filament::label::PlaceLabel;
use filament::label::Rgb;
use filament::label::Slot;
use filament::label::render;
use filament::label::render_place;
use filament::spool_code::SpoolCode;
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::details::stored;
use crate::places;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/filament/labels/colors/{file}", get(color))
        .route("/api/filament/labels/spools/{file}", get(spool))
        .route("/api/filament/labels/places/{file}", get(place))
        .route(
            "/api/filament/labels/new/{file}",
            get(crate::label_preview::preview),
        )
}

/// The choices in a label's address. Any that is left out keeps the label's default.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Picks {
    rgb: Option<String>,
    slot1: Option<String>,
    slot2: Option<String>,
    slot3: Option<String>,
    slot4: Option<String>,
    download: Option<String>,
}

impl Picks {
    /// The choices over `defaults`. `home` is a choice only on a `library` label.
    pub(crate) fn choices(&self, defaults: Choices, library: bool) -> Result<Choices, Failure> {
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
                .filter(|slot| library || !slot.spools_own())
                .ok_or_else(|| refuse(&format!("{text} is not a slot this label can show")))?;
        }
        Ok(Choices { rgb, slots })
    }
}

/// `12.png` → `("12", Png)`; `None` for an unknown file type.
pub(crate) fn split(file: &str) -> Option<(&str, Format)> {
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
    let (filament, color) = state.catalog.color(id)?.ok_or_else(missing)?;
    let choices = picks.choices(Choices::COLOR, false)?;
    // One path segment, as the web app's own links write it, whatever the catalog's id holds.
    let link = format!(
        "{}/filament/catalog/colors/{}",
        state.public_url,
        urlencoding::encode(&color.id)
    );
    let label = Label::for_color(&filament, &color, choices, link);
    let name = format!("{} {} {}", filament.brand.name, filament.name, color.name);
    let draw = move || render(&label, format);
    Ok(answer(draw, format, &name, picks.download.is_some()).await)
}

/// The values of the spool with `code` and the name of its home, the place it lives, as the
/// Places page names it; `None` when no spool has the code.
async fn spool_facts(
    pool: &PgPool,
    code: &str,
) -> Result<Option<(sqlx::types::Json<Stored>, Option<String>)>, sqlx::Error> {
    sqlx::query_as(concat!(
        "select ",
        stored!(),
        ", place_name(p.name, p.label, pr.name) \
         from spools s left join places p on p.id = s.home_place_id \
         left join printers pr on pr.id = p.printer_id where s.code = $1",
    ))
    .bind(code)
    .fetch_optional(pool)
    .await
}

async fn spool(
    State(state): State<AppState>,
    Path(file): Path<String>,
    Query(picks): Query<Picks>,
) -> Result<Response, Failure> {
    let missing = || Failure::NotFound("No spool has that code.".into());
    let (code, format) = split(&file).ok_or_else(missing)?;
    let code = SpoolCode::from(code);
    let (stored, home) = spool_facts(&state.pool, &code).await?.ok_or_else(missing)?;
    let details = stored.0.shown();
    let choices = picks.choices(Choices::SPOOL, true)?;
    // The short link Figma gives the spool, so the QR code stays small.
    let link = format!("{}/filament/s/{code}", state.public_url);
    let label = Label::for_spool(&code, details.as_ref(), home.as_deref(), choices, link);
    Ok(answer(
        move || render(&label, format),
        format,
        &format!("spool {code}"),
        picks.download.is_some(),
    )
    .await)
}

/// The name of the place with `id`, as the Places page names it, when a spool added to it makes
/// it its home: a shelf or cabinet, as adding a spool decides. `None` for any other place.
pub(crate) async fn home_name(pool: &PgPool, id: Uuid) -> Result<Option<String>, sqlx::Error> {
    Ok(place_facts(pool, id)
        .await?
        .filter(|(_, kind, _)| crate::spools::HOME_KINDS.contains(&kind.as_str()))
        .map(|(_, _, name)| name))
}

/// The code, the kind and the name, as its page heads it, of the place with `id`, or `None` when no
/// place has it.
async fn place_facts(
    pool: &PgPool,
    id: Uuid,
) -> Result<Option<(String, String, String)>, sqlx::Error> {
    sqlx::query_as(
        "select p.code, p.kind, place_name(p.name, p.label, pr.name) \
         from places p left join printers pr on pr.id = p.printer_id where p.id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}

/// A place code, by the place's code. It has no choices; only `download` is read. Its QR code
/// opens the place's page at its code.
async fn place(
    State(state): State<AppState>,
    Path(file): Path<String>,
    Query(picks): Query<Picks>,
) -> Result<Response, Failure> {
    let missing = || Failure::NotFound("No place has that code.".into());
    let (code, format) = split(&file).ok_or_else(missing)?;
    let id = places::id_of(&state.pool, code)
        .await?
        .ok_or_else(missing)?;
    let (code, kind, name) = place_facts(&state.pool, id).await?.ok_or_else(missing)?;
    let link = format!("{}/filament/places/{code}", state.public_url);
    let label = PlaceLabel::new(&kind, &name, link);
    let draw = move || render_place(&label, format);
    Ok(answer(
        draw,
        format,
        &format!("place {name}"),
        picks.download.is_some(),
    )
    .await)
}

/// The label `draw` makes, named after `name` when it is saved. Drawing runs on a blocking
/// thread, so it never holds up the requests that read and write spools.
pub(crate) async fn answer(
    draw: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static,
    format: Format,
    name: &str,
    download: bool,
) -> Response {
    let drawn = tokio::task::spawn_blocking(draw).await;
    let bytes = match drawn {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(error)) => {
            tracing::error!(%error, "label could not be drawn");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        Err(error) => {
            tracing::error!(%error, "label drawing stopped");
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
