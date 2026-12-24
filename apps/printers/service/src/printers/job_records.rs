//! What the jobs a printer runs store (#7): the `jobs` rows and their `job_events`. The session's
//! jobs decide what each poll means; this is how it is written and read back.

mod read;
mod summary;

use sea_query::{CaseStatement, Expr, ExprTrait, LockType, Order, Query};
use uuid::Uuid;

use super::errors;
use super::recording::Threshold;
use super::status::PrinterStatus;
use super::usage::{Sample, Subject, Usage};
use crate::database::{Engine, Pool, Transaction, query_pool, query_tx};
pub(super) use read::{already_ended, last_ended, noted, open_job};
pub(super) use summary::material_job_summary;

/// An error as one job records it once: Prism3D's message, and the printer's code or words.
pub(super) type Noted = (String, Option<String>, Option<String>);

/// A job as its session keeps it: an open one, or the one it last ended.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub(super) struct Open {
    pub id: Uuid,
    pub printer_job_id: Option<String>,
    pub name: Option<String>,
    pub paused: bool,
    pub retired_binding: Option<Uuid>,
    pub awaiting_flow: bool,
    pub capture_layers: bool,
    /// Granted only at job opening. Resuming an open job cannot repeat a photo.
    #[sqlx(skip)]
    pub preparation: Option<Uuid>,
}

impl Open {
    /// The step and layer can arrive in separate reports. Once preparation
    /// passes, a replay of layer zero must never start a check.
    pub(super) fn preparing(&mut self, update: &PrinterStatus) -> Option<(Uuid, Uuid)> {
        let revision = self.preparation?;
        let details = update.readings.as_ref().map(|r| &r.details);
        if update.job_state.as_deref() != Some("printing")
            || update.state == "unavailable"
            || details.and_then(|d| d.layer).is_some_and(|layer| layer > 0)
        {
            self.preparation = None;
            return None;
        }
        let details = details?;
        if details.layer != Some(0) || details.preparing.is_none() {
            return None;
        }
        self.preparation = None;
        Some((self.id, revision))
    }
}

/// Opens a job with its started event, keeping the printer's name as it is now.
pub(super) async fn insert_job(
    pool: &Pool,
    printer: Uuid,
    sample: Sample<'_>,
) -> Result<Open, sqlx::Error> {
    let id = Uuid::new_v4();
    let update = sample.update;
    let mut tx = pool.begin().await?;
    // A running or paused job is evidence of printer acceptance, including
    // a print started elsewhere. Opening and qualification are one commit.
    let awaiting_flow = insert_open(&mut tx, id, printer, update).await?;
    insert_event(&mut tx, id, "started").await?;
    let capture_layers = super::timelapses::open(&mut tx, id).await?;
    let preparation = super::store::begin_job(&mut tx, printer).await?;
    let paused = update.job_state.as_deref() == Some("paused");
    if paused {
        insert_event(&mut tx, id, "paused").await?;
    }
    Usage::start(
        &mut tx,
        Subject {
            machine: printer,
            job: id,
        },
        sample,
    )
    .await?;
    // Qualify last: opening and closing both write usage before locking the
    // print stream tail, so their owner transactions cannot invert the order.
    super::print_records::qualify_opening(&mut tx, id, update.filament_flowed).await?;
    tx.commit().await?;
    Ok(Open {
        id,
        printer_job_id: update.job_id.clone(),
        name: update.job_name.clone(),
        paused,
        retired_binding: None,
        awaiting_flow: awaiting_flow && !update.filament_flowed,
        capture_layers,
        preparation,
    })
}

async fn insert_open(
    tx: &mut Transaction<'_>,
    id: Uuid,
    printer: Uuid,
    update: &PrinterStatus,
) -> sqlx::Result<bool> {
    let engine = tx.engine();
    let mut opening = Query::select();
    opening
        .exprs([
            Expr::val(id),
            Expr::col(("p", "id")),
            Expr::val(update.job_name.as_deref()),
            Expr::val(update.job_id.as_deref()),
        ])
        .columns([
            ("p", "name"),
            ("p", "id"),
            ("p", "connection_revision"),
            ("policy", "threshold"),
        ])
        .exprs([tx.now(), tx.now()])
        .from_as("printers", "p")
        .from_as("print_recording_policy", "policy")
        .and_where(Expr::col(("p", "id")).eq(printer))
        .and_where(Expr::col(("policy", "singleton")));
    if engine == Engine::Postgres {
        opening.lock_with_tables(LockType::Share, ["policy"]);
    }
    let statement = Query::insert()
        .into_table("jobs")
        .columns([
            "id",
            "printer_id",
            "name",
            "printer_job_id",
            "printer_name",
            "observed_printer_id",
            "observed_binding",
            "recording_threshold",
            "started_at",
            "created_at",
        ])
        .select_from(opening)
        .expect("the opening query selects each job column")
        .returning(
            Query::returning()
                .expr(Expr::col("recording_threshold").eq(Threshold::FirstFlow.expression(engine))),
        )
        .take();
    query_tx!(tx, statement, query_scalar_with, fetch_one)
}

pub(super) async fn identify(pool: &Pool, job: Uuid, native: &str) -> sqlx::Result<()> {
    let statement = Query::update()
        .table("jobs")
        .value("printer_job_id", native)
        .and_where(Expr::col("id").eq(job))
        .take();
    query_pool!(pool, statement, query_with, execute)?;
    Ok(())
}

/// Preserve the first observation even if the device resets its counter
/// during a pause, disconnect or cancellation.
pub(super) async fn first_flow(pool: &Pool, job: Uuid) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    let statement = Query::update()
        .table("jobs")
        .value("recorded_at", tx.now())
        .and_where(Expr::col("id").eq(job))
        .and_where(
            Expr::col("recording_threshold").eq(Threshold::FirstFlow.expression(tx.engine())),
        )
        .and_where(Expr::col("recorded_at").is_null())
        .take();
    query_tx!(&mut tx, statement, query_with, execute)?;
    tx.commit().await
}

pub(super) async fn event(pool: &Pool, job: Uuid, kind: &str) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    insert_event(&mut tx, job, kind).await?;
    tx.commit().await
}

/// Ends a job, with the event for how it ended when the printer said.
pub(super) async fn close(
    pool: &Pool,
    subject: Subject,
    end: Option<&str>,
    continuous: bool,
    usage: &mut Usage,
    update: Option<&PrinterStatus>,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let mut statement = Query::select();
    statement
        .expr(Expr::col("ended_at").is_null())
        .from("jobs")
        .and_where(Expr::col("id").eq(subject.job));
    if tx.engine() == Engine::Postgres {
        statement.lock(LockType::Update);
    }
    let open: bool = query_tx!(&mut tx, statement, query_scalar_with, fetch_one)?;
    if open {
        finish(&mut tx, subject, end, continuous, usage, update).await?;
    }
    tx.commit().await
}

async fn finish(
    tx: &mut Transaction<'_>,
    subject: Subject,
    end: Option<&str>,
    continuous: bool,
    usage: &mut Usage,
    update: Option<&PrinterStatus>,
) -> sqlx::Result<()> {
    let job = subject.job;
    if let Some(kind) = end {
        insert_event(tx, job, kind).await?;
        if continuous {
            let statement = Query::update()
                .table("timelapses")
                .value("confirmed_end", true)
                .and_where(Expr::col("id").eq(job))
                .and_where(Expr::col("kind").eq("bambu"))
                .take();
            query_tx!(tx, statement, query_with, execute)?;
        }
    }
    let finished = end == Some("finished");
    usage.finish(tx, subject, update, finished).await?;
    let recorded_at = CaseStatement::new()
        .case(
            Expr::col("recording_threshold")
                .eq(Threshold::Completion.expression(tx.engine()))
                .and(Expr::val(finished)),
            tx.now(),
        )
        .finally(Expr::col("recorded_at"));
    let statement = Query::update()
        .table("jobs")
        .value("ended_at", tx.now())
        .value("recorded_at", recorded_at)
        .and_where(Expr::col("id").eq(job))
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}

/// Retire an open job and its usage on machine removal, in the same owner transaction.
pub(super) async fn close_removed(tx: &mut Transaction<'_>, machine: Uuid) -> sqlx::Result<()> {
    let mut statement = Query::select();
    statement
        .column("id")
        .from("jobs")
        .and_where(Expr::col("printer_id").eq(machine))
        .and_where(Expr::col("ended_at").is_null())
        .order_by("id", Order::Asc);
    if tx.engine() == Engine::Postgres {
        statement.lock(LockType::Update);
    }
    let jobs = query_tx!(tx, statement, query_scalar_with, fetch_all)?;
    for job in jobs {
        finish(
            tx,
            Subject { machine, job },
            None,
            false,
            &mut Usage::default(),
            None,
        )
        .await?;
    }
    Ok(())
}

pub(super) async fn insert_error(
    pool: &Pool,
    job: Uuid,
    error: &errors::Shown,
) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    let statement = Query::insert()
        .into_table("job_events")
        .columns([
            "id",
            "job_id",
            "kind",
            "occurred_at",
            "created_at",
            "message",
            "level",
            "code",
            "said",
        ])
        .values([
            Expr::val(Uuid::new_v4()),
            Expr::val(job),
            Expr::val("error"),
            tx.now(),
            tx.now(),
            Expr::val(error.message),
            Expr::val(error.level.as_str()),
            Expr::val(error.code.as_deref()),
            Expr::val(error.said.as_deref()),
        ])
        .expect("each job error column has one value")
        .take();
    query_tx!(&mut tx, statement, query_with, execute)?;
    tx.commit().await
}

async fn insert_event(tx: &mut Transaction<'_>, job: Uuid, kind: &str) -> Result<(), sqlx::Error> {
    let statement = Query::insert()
        .into_table("job_events")
        .columns(["id", "job_id", "kind", "occurred_at", "created_at"])
        .values([
            Expr::val(Uuid::new_v4()),
            Expr::val(job),
            Expr::val(kind),
            tx.now(),
            tx.now(),
        ])
        .expect("each job event column has one value")
        .take();
    query_tx!(tx, statement, query_with, execute)?;
    Ok(())
}
