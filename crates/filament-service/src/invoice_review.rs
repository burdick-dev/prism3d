//! Reviewing a purchase from its invoice or order email (ADR 0026): the person sends the file, and
//! the service answers what it would add, without storing anything. A vendor's parser reads the
//! file; one no parser reads is answered with its kind, for the AI reader. The file is read on a
//! blocking thread and dropped with the request: it is never stored or logged. What a person's model
//! found in a file, read by `prism3d` (ADR 0027), is reviewed the same way.

use axum::Json;
use axum::Router;
use axum::body::Bytes;
use axum::extract::DefaultBodyLimit;
use axum::extract::State;
use axum::extract::rejection::BytesRejection;
use axum::extract::rejection::JsonRejection;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::Response;
use axum::routing::post;
use chrono::DateTime;
use chrono::NaiveDate;
use chrono::Utc;
use filament::invoice::FileKind;
use filament::invoice::Invoice;
use filament::invoice::MAX_FILE;
use filament::invoice::Reading;
use filament::invoice::Refusal;
use filament::invoice::Review;
use filament::invoice::ai::Found;
use filament::invoice::ai::Nothing;
use filament::invoice::read;
use filament::invoice::review;
use sea_query::{Asterisk, Expr, ExprTrait, Func, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde::Serialize;
use serde_json::json;
use sqlx::{AssertSqlSafe, PgConnection};

use crate::AppState;
use crate::Failure;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/filament/invoices/review",
            post(answer).layer(DefaultBodyLimit::max(MAX_FILE)),
        )
        .route("/api/filament/invoices/review/found", post(answer_found))
}

/// The review, and spools already added from the same order.
#[derive(Debug, Serialize)]
struct Answer {
    #[serde(flatten)]
    review: Review,
    repeat: Option<Repeat>,
}

/// Spools already here from the same seller and order number.
#[derive(Debug, Serialize)]
struct Repeat {
    /// When the first of them was added.
    added_on: NaiveDate,
    spools: i64,
}

/// 200 with the review. 422 with `code` `no_parser` and the file's `kind` when no parser reads
/// it, or `too_large`, `not_supported` or `unreadable`. 415 unless the file is sent as
/// `application/octet-stream`, which a page on another site cannot send without asking first.
async fn answer(
    State(state): State<AppState>,
    headers: HeaderMap,
    file: Result<Bytes, BytesRejection>,
) -> Response {
    reviewed(&state, &headers, file)
        .await
        .unwrap_or_else(|stopped| stopped)
}

/// 200 with the review of what a model found in a file, as `prism3d` answered it. 422 with `code`
/// `no_purchase` or `no_items` when it found no invoice.
async fn answer_found(
    State(state): State<AppState>,
    found: Result<Json<Found>, JsonRejection>,
) -> Response {
    let invoice = match found {
        Ok(Json(found)) => found.invoice(),
        Err(rejection) => {
            return failed(Failure::Unreadable(
                rejection.status(),
                rejection.body_text(),
            ));
        }
    };
    match invoice {
        Ok(invoice) => reviewed_invoice(&state, &invoice)
            .await
            .unwrap_or_else(|stopped| stopped),
        Err(nothing) => nothing_found(nothing),
    }
}

/// The answer, or the response that stopped it early.
async fn reviewed(
    state: &AppState,
    headers: &HeaderMap,
    file: Result<Bytes, BytesRejection>,
) -> Result<Response, Response> {
    octet_stream(headers)?;
    let invoice = invoice_in(received(file)?).await?;
    reviewed_invoice(state, &invoice).await
}

/// The review of `invoice`, and spools already added from the same order.
async fn reviewed_invoice(state: &AppState, invoice: &Invoice) -> Result<Response, Response> {
    let review = review(invoice, &state.catalog).map_err(failed)?;
    let mut repeat = None;
    if let Some(number) = &review.order.order_number {
        let mut connection = state.pool.acquire().await.map_err(failed)?;
        repeat = earlier(&mut connection, &review.order.seller, number)
            .await
            .map_err(failed)?;
    }
    Ok(Json(Answer { review, repeat }).into_response())
}

/// 415 unless the file comes as `application/octet-stream`, in any case.
fn octet_stream(headers: &HeaderMap) -> Result<(), Response> {
    let binary = headers
        .get(header::CONTENT_TYPE)
        .and_then(|kind| kind.to_str().ok())
        .is_some_and(|kind| kind.trim().eq_ignore_ascii_case("application/octet-stream"));
    if binary {
        return Ok(());
    }
    Err(failed(Failure::Unreadable(
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "Send the file as application/octet-stream.".to_string(),
    )))
}

/// The file sent, or `too_large` for one over [`MAX_FILE`].
fn received(file: Result<Bytes, BytesRejection>) -> Result<Bytes, Response> {
    file.map_err(|rejection| match rejection.status() {
        StatusCode::PAYLOAD_TOO_LARGE => refused(Refusal::TooLarge),
        status => failed(Failure::Unreadable(status, rejection.body_text())),
    })
}

/// The invoice in `file`, read on a blocking thread.
async fn invoice_in(file: Bytes) -> Result<Invoice, Response> {
    let reading = tokio::task::spawn_blocking(move || read(&file))
        .await
        .unwrap_or_else(|error| {
            tracing::error!(%error, "invoice reading stopped");
            Err(Refusal::Unreadable)
        });
    match reading.map_err(refused)? {
        Reading::Read(invoice) => Ok(invoice),
        Reading::NoParser(kind) => Err(no_parser(kind)),
    }
}

fn failed(failure: impl Into<Failure>) -> Response {
    failure.into().into_response()
}

fn refused(refusal: Refusal) -> Response {
    let code = serde_json::to_value(refusal).unwrap_or_default();
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "error": refusal.message(), "code": code })),
    )
        .into_response()
}

fn nothing_found(nothing: Nothing) -> Response {
    let error = match nothing {
        Nothing::NoPurchase => "No purchase was found in this file.",
        Nothing::NoItems => "No items were found in this purchase.",
    };
    let code = serde_json::to_value(nothing).unwrap_or_default();
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "error": error, "code": code })),
    )
        .into_response()
}

fn no_parser(kind: FileKind) -> Response {
    let error = match kind {
        FileKind::Image => "Reading a photo needs an AI provider.",
        FileKind::Pdf | FileKind::Email => {
            "Prism3D reads Bambu Lab invoices and order emails. Other documents need an AI provider."
        }
    };
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "error": error, "code": "no_parser", "kind": kind })),
    )
        .into_response()
}

/// Spools in the library from `seller`'s order `number`, and when the first was added.
async fn earlier(
    connection: &mut PgConnection,
    seller: &str,
    number: &str,
) -> Result<Option<Repeat>, sqlx::Error> {
    let trimmed = |value: Expr| Func::cust("btrim").arg(value);
    let (sql, args) = Query::select()
        .expr(Func::count(Expr::col(Asterisk)))
        .expr(Func::min(Expr::col("created_at")))
        .from("spools")
        .and_where(Expr::col("removed_at").is_null())
        .and_where(
            Expr::from(Func::lower(trimmed(Expr::col("seller"))))
                .eq(Func::lower(trimmed(Expr::val(seller)))),
        )
        .and_where(Expr::from(trimmed(Expr::col("order_number"))).eq(trimmed(Expr::val(number))))
        .build_sqlx(PostgresQueryBuilder);
    let (spools, first): (i64, Option<DateTime<Utc>>) =
        sqlx::query_as_with(AssertSqlSafe(sql), args)
            .fetch_one(connection)
            .await?;
    Ok(first.map(|first| Repeat {
        added_on: first.date_naive(),
        spools,
    }))
}
