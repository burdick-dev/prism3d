//! Filament a public API client reports a print used (#123 step 6, ADR 0021). The amount comes off
//! what is left of the spool, never below 0 g. Reports for one print of one client add up to one
//! print in the spool's Recent prints. A report sent with the client's own id is counted once: a
//! retry is answered as the first was, and the id reused for another report is refused.

use filament::details::Details;
use rust_decimal::Decimal;
use rust_decimal::RoundingStrategy;
use serde_json::json;
use uuid::Uuid;

use crate::AppState;
use crate::Failure;
use crate::details::Stored;
use crate::details::stored;
use crate::history::Change;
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

/// Who sent a report: a public API client, or a caller of the Spoolman-compatible API, by the
/// allowlist entry that admitted it. Only a client sends a report id or a print.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reporter {
    Client(Uuid),
    Spoolman(Uuid),
}

/// One report from `from`.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub from: Reporter,
    pub id: Option<String>,
    pub amount: Amount,
    pub print: Option<Print>,
}

impl Report {
    /// The public API client that sent the report, if one did.
    fn client(&self) -> Option<Uuid> {
        match self.from {
            Reporter::Client(client) => Some(client),
            Reporter::Spoolman(_) => None,
        }
    }
}

/// The diameter and density a length is weighed with: the diameter bought, or else the
/// filament's first, and the filament's density, each only when it is more than 0.
pub fn measures(details: &Details) -> Option<(f64, f64)> {
    let positive = |value: &f64| *value > 0.0;
    let diameter = details
        .size
        .diameter
        .filter(positive)
        .or_else(|| details.filament.diameters.first().copied().filter(positive))?;
    let density = details.filament.density.filter(positive)?;
    Some((diameter, density))
}

/// The grams `millimeters` of filament weigh, at `diameter` millimeters and `density` g/cm³.
pub fn grams_of_length(millimeters: f64, diameter: f64, density: f64) -> f64 {
    let radius = diameter / 2.0;
    // mm³ to cm³.
    millimeters * std::f64::consts::PI * radius * radius / 1000.0 * density
}

/// The most grams a spool, a print or a report keeps: `numeric(12, 3)`.
const MOST_GRAMS: f64 = 999_999_999.999;

/// Grams to the thousandth the spools keep, refusing what is not a number or too large.
fn kept(grams: f64) -> Result<Decimal, Failure> {
    Decimal::try_from(grams)
        .ok()
        .filter(|_| grams.abs() <= MOST_GRAMS)
        .map(|grams| grams.round_dp_with_strategy(3, RoundingStrategy::MidpointAwayFromZero))
        .ok_or_else(|| Failure::Refused("The amount is too large.".to_string()))
}

impl Amount {
    /// The amount as a report keeps it: its number and `g` or `mm`.
    fn sent(self) -> (f64, &'static str) {
        match self {
            Self::Grams(grams) => (grams, "g"),
            Self::Millimeters(millimeters) => (millimeters, "mm"),
        }
    }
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
    let Some((diameter, density)) = stored.0.shown().as_ref().and_then(measures) else {
        return Err(Failure::Conflict(
            "This spool's diameter or density is not known, so a length can't be weighed. Report \
             grams instead, or add them to the spool."
                .to_string(),
        ));
    };
    kept(grams_of_length(millimeters, diameter, density))
}

/// The report the client sent before with `report`'s id, as it was sent.
type Sent = (Uuid, f64, String, Option<String>);

/// Whether `report` was sent before with its id: `true` for a retry of the same report, for the
/// same spool, amount and print, and `false` for a new one. The same id for a different report
/// is refused. The amount is compared as it was sent, so a length is not weighed again.
async fn seen(change: &mut Change<'_>, report: &Report, spool: Uuid) -> Result<bool, Failure> {
    let (Some(id), Some(client)) = (&report.id, report.client()) else {
        return Ok(false);
    };
    let first: Option<Sent> = sqlx::query_as(
        "select spool_id, amount, amount_unit, print_ref from client_usage_reports \
         where client_id = $1 and report_ref = $2",
    )
    .bind(client)
    .bind(id)
    .fetch_optional(&mut **change)
    .await?;
    let Some(first) = first else {
        return Ok(false);
    };
    let (amount, unit) = report.amount.sent();
    let print = report.print.as_ref().map(|print| print.id.clone());
    if first == (spool, amount, unit.to_string(), print) {
        return Ok(true);
    }
    Err(conflict())
}

fn conflict() -> Failure {
    Failure::Conflict(
        "This report id was sent before for another spool, amount or print.".to_string(),
    )
}

/// Keeps `report`, with its id, as counted. A report with the same id sent meanwhile for another
/// spool is refused.
async fn keep(
    change: &mut Change<'_>,
    report: &Report,
    spool: Uuid,
    grams: Decimal,
) -> Result<(), Failure> {
    let (Some(id), Some(client)) = (&report.id, report.client()) else {
        return Ok(());
    };
    let (amount, unit) = report.amount.sent();
    let kept = sqlx::query(
        "insert into client_usage_reports (client_id, report_ref, spool_id, grams, amount, \
         amount_unit, print_ref) values ($1, $2, $3, $4, $5, $6, $7) on conflict do nothing",
    )
    .bind(client)
    .bind(id)
    .bind(spool)
    .bind(grams)
    .bind(amount)
    .bind(unit)
    .bind(report.print.as_ref().map(|print| print.id.as_str()))
    .execute(&mut **change)
    .await?;
    // Nothing kept means the same id was kept meanwhile, for another spool.
    (kept.rows_affected() == 1)
        .then_some(())
        .ok_or_else(conflict)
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
    // A retry is answered as the first was, even once the spool is used up or its diameter or
    // density changed.
    if seen(&mut change, report, spool.id).await? {
        return Ok(());
    }
    spool.in_use()?;
    let grams = weight(&mut change, spool.id, report.amount).await?;
    if grams <= Decimal::ZERO {
        return Err(Failure::Refused(
            "Report more than 0 g of filament.".to_string(),
        ));
    }
    keep(&mut change, report, spool.id, grams).await?;
    let taken = grams.min(spool.remaining).max(Decimal::ZERO);
    sqlx::query(
        "update spools set remaining_weight_grams = remaining_weight_grams - $2 where id = $1",
    )
    .bind(spool.id)
    .bind(taken)
    .execute(&mut *change)
    .await?;
    if let (Some(print), Some(client)) = (&report.print, report.client()) {
        add_to_print(&mut change, (client, print), spool.id, (grams, taken)).await?;
    }
    let spoolman = match report.from {
        Reporter::Spoolman(entry) => Some(entry),
        Reporter::Client(_) => None,
    };
    let detail = json!({
        "client": report.client(),
        "spoolman": spoolman,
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
    use filament::details::Details;

    use super::grams_of_length;
    use super::kept;
    use super::measures;

    #[test]
    fn a_meter_of_pla_at_one_point_seven_five_millimeters_weighs_about_three_grams() {
        let grams = grams_of_length(1000.0, 1.75, 1.24);
        assert!((grams - 2.982).abs() < 0.001, "{grams}");
    }

    #[test]
    fn a_length_is_weighed_with_the_first_positive_diameter_and_a_positive_density() {
        let of = |bought: Option<f64>, filament: &[f64], density: Option<f64>| {
            let mut details = Details::default();
            details.size.diameter = bought;
            details.filament.diameters = filament.to_vec();
            details.filament.density = density;
            measures(&details)
        };
        assert_eq!(of(Some(2.85), &[1.75], Some(1.24)), Some((2.85, 1.24)));
        assert_eq!(of(Some(0.0), &[1.75, 2.85], Some(1.24)), Some((1.75, 1.24)));
        assert_eq!(of(None, &[1.75], Some(1.24)), Some((1.75, 1.24)));
        assert_eq!(of(Some(0.0), &[0.0], Some(1.24)), None);
        assert_eq!(of(None, &[], Some(1.24)), None);
        assert_eq!(of(Some(1.75), &[], Some(0.0)), None);
        assert_eq!(of(Some(1.75), &[], None), None);
    }

    #[test]
    fn an_amount_is_kept_to_the_thousandth_and_refused_beyond_what_a_spool_holds() {
        assert_eq!(kept(10.3648).ok(), Some("10.365".parse().unwrap()));
        assert!(kept(1e10).is_err());
        assert!(kept(f64::NAN).is_err());
    }
}
