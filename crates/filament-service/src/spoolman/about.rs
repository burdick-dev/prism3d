//! What Spoolman's clients ask the server about itself (ADR 0014): `/info`, `/health`, the
//! locations, the extra fields and the settings they read. Prism3D has no Spoolman settings of its
//! own: a setting it does not have answers as not set, with Spoolman's default, and the
//! locations are your places' names.

use axum::Json;
use axum::extract::Path;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::response::Response;
use serde_json::Value;
use serde_json::json;
use sqlx::PgPool;

use super::message;
use super::spools::invalid;
use crate::AppState;
use crate::Failure;
use crate::public_api::places;

/// The Spoolman release this API follows, which clients read as the server's version.
const RELEASE: &str = "0.27.1";

/// The settings Prism3D does not have, as Spoolman answers one that is not set: its default,
/// JSON-encoded, and its type.
const NOT_SET: [(&str, &str, &str); 2] = [
    ("currency", "\"EUR\"", "string"),
    ("round_prices", "false", "boolean"),
];

pub async fn info() -> Json<Value> {
    Json(json!({
        "version": RELEASE,
        "debug_mode": false,
        "automatic_backups": false,
        "data_dir": "",
        "logs_dir": "",
        "backups_dir": "",
        "db_type": "postgres",
        "external_db_name": "",
        "update_available": false,
    }))
}

pub async fn health() -> Json<Value> {
    Json(json!({ "status": "healthy" }))
}

/// Each place's name, in the workshop's order, as one name a client may give a spool.
async fn names(pool: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    let places = places::named(pool).await?;
    let mut names: Vec<String> = Vec::new();
    for (_, name) in places {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

/// The code of the place a client's `location` names, case ignored: `None` for no location,
/// which takes a spool out of every place, or the 400 for a name no place, or several, has.
pub async fn place_named(
    pool: &PgPool,
    location: Option<&str>,
) -> Result<Result<Option<String>, Response>, sqlx::Error> {
    let Some(name) = location.map(str::trim).filter(|name| !name.is_empty()) else {
        return Ok(Ok(None));
    };
    let places = places::named(pool).await?;
    let codes: Vec<&String> = places
        .iter()
        .filter(|(_, place)| place.trim().to_lowercase() == name.to_lowercase())
        .map(|(code, _)| code)
        .collect();
    Ok(match codes.as_slice() {
        [code] => Ok(Some((*code).clone())),
        [] => Err(message(
            StatusCode::BAD_REQUEST,
            &format!("No place is named {name}. Use a name /location lists."),
        )),
        _ => Err(message(
            StatusCode::BAD_REQUEST,
            &format!(
                "{} places are named {name}. Rename one in Prism3D to tell them apart.",
                codes.len()
            ),
        )),
    })
}

pub async fn locations(State(state): State<AppState>) -> Result<Json<Value>, Failure> {
    Ok(Json(json!(names(&state.pool).await?)))
}

/// The extra fields of vendors, filaments or spools: none, since Prism3D defines none.
pub async fn fields(Path(entity): Path<String>) -> Response {
    if ["vendor", "filament", "spool"].contains(&entity.as_str()) {
        return Json(json!([])).into_response();
    }
    let said = "Input should be 'vendor', 'filament' or 'spool'";
    invalid(json!(["path", "entity_type"]), "enum", said, json!(entity))
}

/// A setting a client reads: the locations, one Prism3D does not have, or 404.
pub async fn setting(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Response, Failure> {
    if key == "locations" {
        let value = json!(names(&state.pool).await?).to_string();
        let answer = json!({ "value": value, "is_set": true, "type": "array" });
        return Ok(Json(answer).into_response());
    }
    Ok(match not_set(&key) {
        Some(answer) => Json(answer).into_response(),
        None => message(StatusCode::NOT_FOUND, "Setting not found."),
    })
}

fn not_set(key: &str) -> Option<Value> {
    NOT_SET
        .iter()
        .find(|(name, _, _)| *name == key)
        .map(|(_, value, kind)| json!({ "value": value, "is_set": false, "type": kind }))
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;

    use super::*;

    #[test]
    fn a_setting_prism3d_does_not_have_answers_as_not_set() {
        let currency = not_set("currency").expect("currency");
        assert_eq!(
            currency,
            json!({ "value": "\"EUR\"", "is_set": false, "type": "string" })
        );
        let decoded: Value = serde_json::from_str(currency["value"].as_str().unwrap()).unwrap();
        assert_eq!(decoded, "EUR");
        assert_eq!(not_set("round_prices").unwrap()["value"], "false");
        assert_eq!(not_set("dashboard_groups"), None);
    }

    #[tokio::test]
    async fn the_server_answers_as_the_spoolman_release_it_follows() {
        let Json(info) = info().await;
        assert_eq!(info["version"], "0.27.1");
        assert_eq!(info["debug_mode"], false);
        let Json(health) = health().await;
        assert_eq!(health, json!({ "status": "healthy" }));
    }

    #[tokio::test]
    async fn there_are_no_extra_fields_and_no_other_kind_of_thing_to_have_them() {
        let none = fields(Path("spool".to_string())).await;
        let bytes = to_bytes(none.into_body(), usize::MAX).await.unwrap();
        assert_eq!(&bytes[..], b"[]");
        let wrong = fields(Path("printer".to_string())).await;
        assert_eq!(wrong.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}
