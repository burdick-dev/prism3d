//! Filament a public API client reports a print used (#123 step 6, ADR 0021). The amount comes off
//! what is left of the spool, never below 0 g. Reports for one print of one client add up to one
//! print in the spool's Recent prints. A report sent with the client's own id is counted once: a
//! retry is answered as the first was, and the id reused for another report is refused.

use rust_decimal::Decimal;
use rust_decimal::RoundingStrategy;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::details::stored;
use crate::history::Change;
use crate::history::Current;
use crate::history::current;
use crate::history::record;

/// What a print used, as a client measured it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Amount {
    Grams(f64),
    Millimeters(f64),
}

/// The print a report belongs to, by the client's own id for it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Print {
    pub id: String,
    pub name: Option<String>,
    pub printer: Option<String>,
    /// `printing`, `finished`, `failed` or `cancelled`.
    pub outcome: Option<String>,
}

/// One report from the client `client`.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub client: Uuid,
    pub id: Option<String>,
    pub amount: Amount,
    pub print: Option<Print>,
}

/// The grams `millimeters` of filament weigh, at `diameter` millimeters and `density` g/cm³.
pub fn grams_of_length(millimeters: f64, diameter: f64, density: f64) -> f64 {
    let radius = diameter / 2.0;
    // mm³ to cm³.
    millimeters * std::f64::consts::PI * radius * radius / 1000.0 * density
}

/// Grams to the thousandth the spools keep.
fn kept(grams: f64) -> Result<Decimal, Failure> {
    Decimal::try_from(grams)
        .map(|grams| grams.round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero))
        .map_err(|_| Failure::Refused("The amount is too large.".to_string()))
}

/// The grams `amount` is on the spool `id`: a length is weighed with the spool's diameter and
/// density, so a spool that knows neither is refused.
async fn weight(change: &mut Change<'_>, id: Uuid, amount: Amount) -> Result<Decimal, Failure> {
    let millimeters = match amount {
        Amount::Grams(grams) => return kept(grams),
        Amount::Millimeters(millimeters) => millimeters,
    };
    let stored: sqlx::types::Json<Stored> = sqlx::query_scalar(concat!(
        "select ",
        stored!(),
        " from spools s where s.id = $1"
    ))
    .bind(id)
    .fetch_one(&mut **change)
    .await?;
    let details = stored.0.shown();
    let diameter = details.as_ref().and_then(|details| details.size.diameter);
    let density = details
        .as_ref()
        .and_then(|details| details.filament.density);
    let (Some(diameter), Some(density)) = (diameter, density) else {
        return Err(Failure::Conflict(
            "This spool's diameter or density is not known, so a length can't be weighed. Report \
             grams instead, or add them to the spool."
                .to_string(),
        ));
    };
    kept(grams_of_length(millimeters, diameter, density))
}

/// Whether the report `id` was sent before: `false` for a new one, which is kept, and `true` for a
/// retry of the same report. The same id for a different report is refused.
async fn seen(
    change: &mut Change<'_>,
    report: &Report,
    spool: &Current,
    grams: Decimal,
) -> Result<bool, Failure> {
    let Some(id) = &report.id else {
        return Ok(false);
    };
    let print = report.print.as_ref().map(|print| print.id.as_str());
    let kept = sqlx::query(
        "insert into client_usage_reports (client_id, report_ref, spool_id, grams, print_ref) \
         values ($1, $2, $3, $4, $5) on conflict do nothing",
    )
    .bind(report.client)
    .bind(id)
    .bind(spool.id)
    .bind(grams)
    .bind(print)
    .execute(&mut **change)
    .await?;
    if kept.rows_affected() == 1 {
        return Ok(false);
    }
    let first: (Uuid, Decimal, Option<String>) = sqlx::query_as(
        "select spool_id, grams, print_ref from client_usage_reports \
         where client_id = $1 and report_ref = $2",
    )
    .bind(report.client)
    .bind(id)
    .fetch_one(&mut **change)
    .await?;
    if first == (spool.id, grams, print.map(str::to_string)) {
        return Ok(true);
    }
    Err(Failure::Conflict(
        "This report id was sent before for another spool, amount or print.".to_string(),
    ))
}

/// Adds `grams`, of which `taken` came off the spool, to the client's print on it.
async fn add_to_print(
    change: &mut Change<'_>,
    (client, print): (Uuid, &Print),
    spool: Uuid,
    (grams, taken): (Decimal, Decimal),
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "insert into client_prints (id, client_id, print_ref, spool_id, name, printer, outcome, \
         grams, taken) values (gen_random_uuid(), $1, $2, $3, $4, $5, $6, $7, $8) \
         on conflict (client_id, print_ref, spool_id) do update set \
         grams = client_prints.grams + excluded.grams, taken = client_prints.taken + excluded.taken, \
         name = coalesce(excluded.name, client_prints.name), \
         printer = coalesce(excluded.printer, client_prints.printer), \
         outcome = coalesce(excluded.outcome, client_prints.outcome), updated_at = now()",
    )
    .bind(client)
    .bind(&print.id)
    .bind(spool)
    .bind(&print.name)
    .bind(&print.printer)
    .bind(&print.outcome)
    .bind(grams)
    .bind(taken)
    .execute(&mut **change)
    .await?;
    Ok(())
}

/// Takes what `report` says a print used off the spool `code`, which must be in use.
pub async fn report(state: &AppState, code: &str, report: &Report) -> Result<(), Failure> {
    let mut change = state.pool.begin().await?;
    let spool = current(&mut change, code).await?;
    let grams = weight(&mut change, spool.id, report.amount).await?;
    if grams <= Decimal::ZERO {
        return Err(Failure::Refused(
            "Report more than 0 g of filament.".to_string(),
        ));
    }
    // A retry is answered as the first was, even once the spool is used up; a new report is
    // kept only if it is counted, as the change is not committed otherwise.
    if seen(&mut change, report, &spool, grams).await? {
        return Ok(());
    }
    spool.in_use()?;
    let taken = grams.min(spool.remaining).max(Decimal::ZERO);
    sqlx::query(
        "update spools set remaining_weight_grams = remaining_weight_grams - $2 where id = $1",
    )
    .bind(spool.id)
    .bind(taken)
    .execute(&mut *change)
    .await?;
    if let Some(print) = &report.print {
        add_to_print(
            &mut change,
            (report.client, print),
            spool.id,
            (grams, taken),
        )
        .await?;
    }
    let detail = json!({
        "client": report.client,
        "report": report.id,
        "print": report.print.as_ref().map(|print| &print.id),
        "grams": grams,
        "taken": taken,
    });
    record(&mut change, spool.id, "usage_reported", detail).await?;
    change.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::grams_of_length;

    #[test]
    fn a_meter_of_pla_at_one_point_seven_five_millimeters_weighs_about_three_grams() {
        let grams = grams_of_length(1000.0, 1.75, 1.24);
        assert!((grams - 2.982).abs() < 0.001, "{grams}");
    }
}
