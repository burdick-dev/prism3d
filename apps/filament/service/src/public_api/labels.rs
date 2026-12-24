//! Spool, catalog color and place labels through the public API (ADR 0021), as PNG, SVG or PDF.
//! Each draws the same label the app does, as `format`, `rgb` and `slots` choose.

use std::collections::HashMap;

use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::response::Response;
use filament::label::Choices;
use filament::label::Format;
use filament::label::Rgb;
use filament::label::Slot;
use filament::spool_code::SpoolCode;

use super::Params;
use super::caller::Caller;
use super::problem::FieldError;
use super::problem::Problem;
use crate::AppState;
use crate::labels;

const SCOPE: &str = "labels:read";

/// The file `format` asks for; PNG when it is left out.
fn format(params: &Params, errors: &mut Vec<FieldError>) -> Format {
    let format = params
        .get("format")
        .map_or(Some(Format::Png), Format::parse);
    format.unwrap_or_else(|| {
        errors.push(FieldError::parameter("format", "Send png, svg or pdf."));
        Format::Png
    })
}

/// The slots `text` names, four of them in order. `home` is a slot only a `library` label has.
fn slots(text: &str, library: bool) -> Option<[Slot; 4]> {
    let slots: Vec<Slot> = text
        .split(',')
        .map(|slot| Slot::parse(slot.trim()).filter(|slot| library || !slot.spools_own()))
        .collect::<Option<_>>()?;
    slots.try_into().ok()
}

/// The choices `rgb` and `slots` make over `defaults`.
fn choices(
    params: &Params,
    defaults: Choices,
    library: bool,
    errors: &mut Vec<FieldError>,
) -> Choices {
    let rgb = params.get("rgb").map_or(Some(defaults.rgb), Rgb::parse);
    if rgb.is_none() {
        errors.push(FieldError::parameter("rgb", "Send hex, rgb or none."));
    }
    let picked = params
        .get("slots")
        .map_or(Some(defaults.slots), |text| slots(text, library));
    if picked.is_none() {
        let home = if library { "home, " } else { "" };
        errors.push(FieldError::parameter(
            "slots",
            format!(
                "Send four of nozzle, bed, dry, td, fan, chamber, max_flow, density, {home}empty, \
                 such as nozzle,bed,dry,chamber."
            ),
        ));
    }
    Choices {
        rgb: rgb.unwrap_or(defaults.rgb),
        slots: picked.unwrap_or(defaults.slots),
    }
}

/// The file and choices a label asks for, or each thing wrong with them.
fn asked(params: &Params, defaults: Choices, library: bool) -> Result<(Format, Choices), Problem> {
    let mut errors = Vec::new();
    let format = format(params, &mut errors);
    let choices = choices(params, defaults, library, &mut errors);
    if errors.is_empty() {
        Ok((format, choices))
    } else {
        Err(Problem::invalid(errors))
    }
}

pub async fn spool(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, Problem> {
    caller.needs(SCOPE)?;
    let asked = asked(&Params(params), Choices::SPOOL, true)?;
    Ok(labels::draw_spool(&state, &code, asked, false).await?)
}

pub async fn color(
    caller: Caller,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, Problem> {
    caller.needs(SCOPE)?;
    let asked = asked(&Params(params), Choices::COLOR, false)?;
    Ok(labels::draw_color(&state, &id, asked, false).await?)
}

pub async fn place(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, Problem> {
    caller.needs(SCOPE)?;
    let mut errors = Vec::new();
    let format = format(&Params(params), &mut errors);
    if !errors.is_empty() {
        return Err(Problem::invalid(errors));
    }
    Ok(labels::draw_place(&state, &code, format, false).await?)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use filament::label::Choices;
    use filament::label::Format;
    use filament::label::Rgb;
    use filament::label::Slot;

    use super::Params;
    use super::asked;

    fn params(pairs: &[(&str, &str)]) -> Params {
        Params(
            pairs
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect::<HashMap<_, _>>(),
        )
    }

    #[test]
    fn a_label_is_a_png_with_its_defaults_unless_asked_otherwise() {
        let (format, choices) = asked(&params(&[]), Choices::SPOOL, true)
            .map_err(|_| "refused")
            .unwrap();
        assert_eq!(format, Format::Png);
        assert_eq!(choices, Choices::SPOOL);
        let (format, choices) = asked(
            &params(&[
                ("format", "pdf"),
                ("rgb", "none"),
                ("slots", "nozzle,bed,dry,home"),
            ]),
            Choices::SPOOL,
            true,
        )
        .map_err(|_| "refused")
        .unwrap();
        assert_eq!(format, Format::Pdf);
        assert_eq!(choices.rgb, Rgb::None);
        assert_eq!(choices.slots[3], Slot::Home);
    }

    #[test]
    fn a_wrong_format_rgb_or_slots_is_named_and_only_a_spool_has_home() {
        let refused = asked(
            &params(&[("format", "gif"), ("rgb", "cmyk"), ("slots", "nozzle,bed")]),
            Choices::SPOOL,
            true,
        )
        .err()
        .unwrap();
        let wrong: Vec<String> = refused.body()["errors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|error| error["pointer"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(wrong, ["#/format", "#/rgb", "#/slots"]);
        let home = params(&[("slots", "nozzle,bed,dry,home")]);
        assert!(asked(&home, Choices::COLOR, false).is_err());
    }
}
