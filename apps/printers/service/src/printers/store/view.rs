//! Read the same printer card for the fleet and for a single printer.

use chrono::{TimeDelta, Utc};
use sea_query::{Expr, ExprTrait, Order, Query, SelectStatement};
use sqlx::types::Json;
use uuid::Uuid;

use super::PRINTERS;
use crate::database::{
    Engine, Pool,
    expressions::{duration_seconds, epoch},
    query_pool,
};
use crate::postgres::is_not_distinct_from;
use crate::printers::{
    camera,
    errors::Raised,
    status::{Details, Slot, Toolhead},
};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Printer {
    pub id: Uuid,
    pub name: String,
    pub location: Option<String>,
    pub address: String,
    pub status: Option<String>,
    pub job_state: Option<String>,
    pub job_name: Option<String>,
    pub job_progress: Option<f64>,
    pub nozzle_temp: Option<f64>,
    pub bed_temp: Option<f64>,
    pub model: Option<String>,
    pub toolheads: Option<Json<Vec<Toolhead>>>,
    pub chamber_temp: Option<f64>,
    pub print_duration: Option<f64>,
    pub remaining_seconds: Option<f64>,
    pub slots: Option<Json<Vec<Slot>>>,
    pub light_on: Option<bool>,
    pub has_token: bool,
    pub serial: Option<String>,
    pub(in crate::printers) connection_revision: Option<Uuid>,
    /// Admin preview precondition, including the discovery report it displayed.
    #[sqlx(skip)]
    pub(in crate::printers) overlay_revision: Vec<Uuid>,
    pub(in crate::printers) developer_mode: Option<String>,
    pub(in crate::printers) bambu_manual: bool,
    pub details: Option<Json<Details>>,
    /// The errors the printer last reported.
    pub errors: Option<Json<Vec<Raised>>>,
    /// When Prism3D saw the last job end, in Unix seconds; `None` when it did not see it end.
    pub job_ended_at: Option<f64>,
    /// Whether a person has said the plate is clear since the last job ended.
    pub plate_cleared: bool,
    pub(in crate::printers) preparation_result: Option<String>,
    /// When Prism3D last heard from the printer before it stopped answering, in Unix seconds.
    pub offline_since: Option<f64>,
    /// How long the printer was gone, in seconds, for a minute after it answers again.
    pub offline_for: Option<f64>,
    /// When the job resumed, in Unix seconds, for a minute after it does.
    pub resumed_at: Option<f64>,
    /// How long the job was paused, in seconds, for a minute after it resumes.
    pub paused_for: Option<f64>,
    /// When the job paused, in Unix seconds, while it is paused and Prism3D saw it pause.
    pub paused_at: Option<f64>,
    /// When Prism3D first saw the current job, in Unix seconds, while there is one.
    pub job_started_at: Option<f64>,
    /// When the door opened during the current job, in Unix seconds, while it is open.
    pub door_opened_at: Option<f64>,
    pub(in crate::printers) camera_rotation: Option<i16>,
    #[sqlx(flatten)]
    pub(in crate::printers) external: camera::External,
    #[sqlx(flatten)]
    pub(in crate::printers) discovery: camera::Discovery,
}

#[derive(sqlx::FromRow)]
struct Card {
    #[sqlx(flatten)]
    printer: Printer,
    saved_connection_revision: Uuid,
    camera_revision: Uuid,
    still_revision: Uuid,
    webcam_revision: Uuid,
}

impl Card {
    fn into_printer(mut self) -> Printer {
        self.printer.overlay_revision = vec![
            self.saved_connection_revision,
            self.camera_revision,
            self.still_revision,
            self.webcam_revision,
        ];
        self.printer
    }
}

/// The same card fields and time expressions for a single printer and the fleet.
fn cards(engine: Engine) -> SelectStatement {
    let bambu = Expr::col("protocol").eq("bambu");
    let expose_binding = bambu.clone().or(Expr::col("protocol")
        .eq("prusalink")
        .and(Expr::col("prusa_hardware").is_not_null()));
    let job = Query::select()
        .expr(epoch(engine, Expr::col("started_at")))
        .from("jobs")
        .and_where(Expr::col(("jobs", "printer_id")).eq(Expr::col((PRINTERS, "id"))))
        .and_where(Expr::col("ended_at").is_null())
        .and_where(is_not_distinct_from(
            Expr::col(("jobs", "name")),
            Expr::col((PRINTERS, "job_name")),
        ))
        .take();
    let mut cards = Query::select();
    cards
        .columns([
            "id",
            "name",
            "location",
            "address",
            "status",
            "job_state",
            "job_name",
            "job_progress",
            "nozzle_temp",
            "bed_temp",
            "model",
            "toolheads",
            "chamber_temp",
            "print_duration",
            "remaining_seconds",
            "slots",
            "light_on",
            "serial",
            "bambu_manual",
            "details",
            "errors",
            "camera_url",
            "camera_kind",
            "snapshot_url",
            "camera_revision",
            "still_revision",
            "camera_source",
            "automatic_camera",
            "webcams",
            "webcam_revision",
            "camera_rotation",
            "plate_cleared",
            "preparation_result",
        ])
        .expr_as(Expr::col("access_token").is_not_null(), "has_token")
        .expr_as(
            Expr::case(expose_binding, Expr::col("connection_revision")).finally(Expr::null()),
            "connection_revision",
        )
        .expr_as(
            Expr::col("connection_revision"),
            "saved_connection_revision",
        )
        .expr_as(
            Expr::case(bambu, Expr::col("developer_mode")).finally(Expr::null()),
            "developer_mode",
        )
        .expr_as(job, "job_started_at")
        .from(PRINTERS)
        .and_where(Expr::col("address").is_not_null());
    card_times(&mut cards, engine);
    cards
}

fn card_times(cards: &mut SelectStatement, engine: Engine) {
    let minute_ago = match engine {
        Engine::Postgres => crate::postgres::minute_ago(),
        Engine::Sqlite => Expr::val(Utc::now() - TimeDelta::minutes(1)),
    };
    let recently_resumed = Expr::col("resumed_at").gt(minute_ago.clone());
    let epoch = |name| epoch(engine, Expr::col(name));
    cards
        .expr_as(epoch("job_ended_at"), "job_ended_at")
        .expr_as(epoch("offline_since"), "offline_since")
        .expr_as(
            Expr::case(
                Expr::col("back_at").gt(minute_ago),
                duration_seconds(engine, Expr::col("offline_since"), Expr::col("back_at")),
            )
            .finally(Expr::null()),
            "offline_for",
        )
        .expr_as(
            Expr::case(recently_resumed.clone(), epoch("resumed_at")).finally(Expr::null()),
            "resumed_at",
        )
        .expr_as(
            Expr::case(
                recently_resumed,
                duration_seconds(engine, Expr::col("paused_at"), Expr::col("resumed_at")),
            )
            .finally(Expr::null()),
            "paused_for",
        )
        .expr_as(
            Expr::case(Expr::col("job_state").eq("paused"), epoch("paused_at"))
                .finally(Expr::null()),
            "paused_at",
        )
        .expr_as(epoch("door_opened_at"), "door_opened_at");
}

pub async fn list(pool: &Pool) -> Result<Vec<Printer>, sqlx::Error> {
    let cards = cards(pool.engine()).order_by("name", Order::Asc).take();
    let rows: Vec<Card> = query_pool!(pool, cards, query_as_with, fetch_all)?;
    Ok(rows.into_iter().map(Card::into_printer).collect())
}

/// One saved printer, as the list shows it.
pub async fn printer(pool: &Pool, id: Uuid) -> Result<Option<Printer>, sqlx::Error> {
    let card = cards(pool.engine())
        .and_where(Expr::col("id").eq(id))
        .take();
    let row: Option<Card> = query_pool!(pool, card, query_as_with, fetch_optional)?;
    Ok(row.map(Card::into_printer))
}
