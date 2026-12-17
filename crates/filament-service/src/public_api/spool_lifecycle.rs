//! Removing, restoring and deleting a spool through the public API (ADR 0021). Each calls the same
//! change the app's routes do.

use std::collections::HashMap;

use axum::extract::Path;
use axum::extract::Query;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use filament::spool_code::SpoolCode;

use super::Params;
use super::caller::Caller;
use super::problem::FieldError;
use super::problem::Problem;
use super::spools::answered;
use crate::AppState;
use crate::Failure;
use crate::deleting;
use crate::removal;

const SPOOLS: &str = "spools:write";
const CONDITION: &str = "condition:write";

/// The alphabet of a spool's code: no 0, O, 1, I or L.
fn is_code(code: &str) -> bool {
    code.len() == 5
        && code
            .chars()
            .all(|c| matches!(c, '2'..='9' | 'A'..='H' | 'J' | 'K' | 'M' | 'N' | 'P'..='Z'))
}

pub async fn remove(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, Problem> {
    caller.needs(SPOOLS)?;
    let units = Params(params).only_units()?;
    removal::take_away(&state, &code).await?;
    answered(&state, &code, units).await
}

pub async fn restore(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, Problem> {
    caller.needs(SPOOLS)?;
    let units = Params(params).only_units()?;
    removal::bring_back(&state, &code).await?;
    answered(&state, &code, units).await
}

/// The replacement and whether to take the usage off it, or each thing wrong with them.
fn deleting_with(params: &Params) -> Result<(Option<SpoolCode>, bool), Problem> {
    let mut errors = Vec::new();
    let replacement = params.get("replacement").map(SpoolCode::from);
    if replacement.as_deref().is_some_and(|code| !is_code(code)) {
        errors.push(FieldError::parameter(
            "replacement",
            "Send the replacement spool's five-character code.",
        ));
    }
    // Left out, the usage is taken off the replacement too.
    let take_usage = params.get("take_usage").is_none() || params.flag("take_usage", &mut errors);
    if errors.is_empty() {
        Ok((replacement, take_usage))
    } else {
        Err(Problem::invalid(errors))
    }
}

/// Deletes a spool. Naming a replacement changes its history and may take grams off it, so it
/// needs `condition:write` too.
pub async fn delete(
    caller: Caller,
    State(state): State<AppState>,
    Path(code): Path<SpoolCode>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<Response, Problem> {
    caller.needs(SPOOLS)?;
    let (replacement, take_usage) = deleting_with(&Params(params))?;
    if replacement.is_some() {
        caller.needs(CONDITION)?;
    }
    let replacing = replacement.as_deref();
    match deleting::delete_spool(&state, &code, replacing, take_usage).await {
        Ok(()) => Ok(StatusCode::NO_CONTENT.into_response()),
        // Every refusal of a delete is about the replacement it names.
        Err(Failure::Refused(detail)) => Err(Problem::invalid(vec![FieldError::parameter(
            "replacement",
            detail,
        )])),
        Err(failure) => Err(failure.into()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::Params;
    use super::deleting_with;
    use super::is_code;

    fn params(pairs: &[(&str, &str)]) -> Params {
        Params(
            pairs
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect::<HashMap<_, _>>(),
        )
    }

    #[test]
    fn a_code_is_five_characters_of_its_alphabet() {
        assert!(is_code("R4T9X"));
        assert!(!is_code("R4T9"));
        assert!(!is_code("R4T9O"));
        assert!(!is_code("r4t9x"));
    }

    #[test]
    fn a_delete_takes_the_usage_unless_asked_not_to_and_reads_the_code_in_capitals() {
        let (none, take) = deleting_with(&params(&[])).map_err(|_| "refused").unwrap();
        assert!(none.is_none() && take);
        let (code, take) = deleting_with(&params(&[
            ("replacement", "r4t9x"),
            ("take_usage", "false"),
        ]))
        .map_err(|_| "refused")
        .unwrap();
        assert_eq!(code.as_deref(), Some("R4T9X"));
        assert!(!take);
        assert!(deleting_with(&params(&[("replacement", "nope")])).is_err());
        assert!(deleting_with(&params(&[("take_usage", "yes")])).is_err());
    }
}
