use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use sqlx::types::Json;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::moonraker;

#[derive(Clone)]
pub struct Sessions {
    tasks: Arc<std::sync::Mutex<HashMap<Uuid, JoinHandle<()>>>>,
    every: Duration,
}

impl Default for Sessions {
    fn default() -> Self {
        Self::new(Duration::from_secs(2))
    }
}

impl Sessions {
    pub fn new(every: Duration) -> Self {
        Self {
            tasks: Arc::new(std::sync::Mutex::new(HashMap::new())),
            every,
        }
    }

    /// Ends the session for one printer. A later `watch` starts a new one.
    pub fn stop(&self, id: Uuid) {
        if let Some(handle) = self.tasks.lock().expect("printer sessions").remove(&id) {
            handle.abort();
        }
    }

    pub fn is_watching(&self, id: Uuid) -> bool {
        self.tasks
            .lock()
            .expect("printer sessions")
            .contains_key(&id)
    }

    pub fn watch(
        &self,
        http: reqwest::Client,
        pool: PgPool,
        id: Uuid,
        address: String,
        token: Option<String>,
    ) {
        let mut tasks = self.tasks.lock().expect("printer sessions");
        if tasks.contains_key(&id) {
            return;
        }
        let every = self.every;
        let sessions = self.tasks.clone();
        let handle = tokio::spawn(async move {
            let mut reachable = true;
            loop {
                let update = match moonraker::status(&http, &address, token.as_deref()).await {
                    Ok(status) => status,
                    Err(()) => moonraker::PrinterStatus {
                        state: "unavailable".to_string(),
                        job_state: None,
                        job_name: None,
                        job_progress: None,
                        print_duration: None,
                        readings: Some(moonraker::Readings::default()),
                    },
                };
                let readings = update.readings.as_ref();
                let now_reachable = update.state != "unavailable";
                if now_reachable != reachable {
                    if now_reachable {
                        tracing::info!(printer = %id, "printer is answering again");
                    } else {
                        tracing::warn!(printer = %id, %address, "printer stopped answering");
                    }
                    reachable = now_reachable;
                }
                let written = sqlx::query(
                    "update printers
                     set status = $2, job_state = $3, job_name = $4, job_progress = $5,
                         print_duration = $9,
                         nozzle_temp = CASE WHEN $6 THEN $7 ELSE nozzle_temp END,
                         bed_temp = CASE WHEN $6 THEN $8 ELSE bed_temp END,
                         chamber_temp = CASE WHEN $6 THEN $10 ELSE chamber_temp END,
                         toolheads = CASE WHEN $6 THEN $11 ELSE toolheads END,
                         slots = CASE WHEN $6 THEN $12 ELSE slots END
                     where id = $1",
                )
                .bind(id)
                .bind(&update.state)
                .bind(&update.job_state)
                .bind(&update.job_name)
                .bind(update.job_progress)
                .bind(readings.is_some())
                .bind(readings.and_then(|readings| readings.nozzle))
                .bind(readings.and_then(|readings| readings.bed))
                .bind(update.print_duration)
                .bind(readings.and_then(|readings| readings.chamber))
                .bind(readings.map(|readings| Json(readings.toolheads.clone())))
                .bind(readings.and_then(|readings| readings.slots.clone().map(Json)))
                .execute(&pool)
                .await;
                if let Err(error) = &written {
                    tracing::warn!(printer = %id, %error, "printer status was not saved");
                }
                // The printer was removed while this poll ran. A database error is not that.
                if written.is_ok_and(|done| done.rows_affected() == 0) {
                    let mut tasks = sessions.lock().expect("printer sessions");
                    if tasks
                        .get(&id)
                        .is_some_and(|handle| handle.id() == tokio::task::id())
                    {
                        tasks.remove(&id);
                    }
                    return;
                }
                tokio::time::sleep(every).await;
            }
        });
        tasks.insert(id, handle);
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Printer {
    pub id: Uuid,
    pub name: String,
    pub address: String,
    pub status: Option<String>,
    pub job_state: Option<String>,
    pub job_name: Option<String>,
    pub job_progress: Option<f64>,
    pub nozzle_temp: Option<f64>,
    pub bed_temp: Option<f64>,
    pub model: Option<String>,
    pub toolheads: Option<Json<Vec<moonraker::Toolhead>>>,
    pub chamber_temp: Option<f64>,
    pub print_duration: Option<f64>,
    pub slots: Option<Json<Vec<moonraker::Slot>>>,
    pub has_token: bool,
}

pub async fn list(pool: &PgPool) -> Result<Vec<Printer>, sqlx::Error> {
    sqlx::query_as(
        "select id, name, address, status, job_state, job_name, job_progress,
                nozzle_temp, bed_temp, model, toolheads, chamber_temp,
                print_duration, slots, access_token is not null as has_token
         from printers
         where address is not null
         order by name",
    )
    .fetch_all(pool)
    .await
}

pub async fn insert(
    pool: &PgPool,
    name: &str,
    address: &str,
    token: Option<&str>,
    model: &str,
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into printers (id, name, protocol, address, access_token, status, model)
         values ($1, $2, 'moonraker', $3, $4, 'connected', $5)",
    )
    .bind(id)
    .bind(name.trim())
    .bind(address)
    .bind(token)
    .bind(model)
    .execute(pool)
    .await?;
    Ok(id)
}

pub async fn resume(
    pool: &PgPool,
    http: &reqwest::Client,
    sessions: &Sessions,
) -> Result<(), sqlx::Error> {
    let rows: Vec<(Uuid, String, Option<String>)> =
        sqlx::query_as("select id, address, access_token from printers where address is not null")
            .fetch_all(pool)
            .await?;
    for (id, address, token) in rows {
        let token = token.filter(|token| !token.trim().is_empty());
        sessions.watch(http.clone(), pool.clone(), id, address, token);
    }
    Ok(())
}

pub struct Connection {
    pub address: String,
    pub token: Option<String>,
}

pub async fn connection(pool: &PgPool, id: Uuid) -> Result<Option<Connection>, sqlx::Error> {
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "select address, access_token from printers where id = $1 and address is not null",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(address, token)| Connection { address, token }))
}

pub async fn update(
    pool: &PgPool,
    id: Uuid,
    name: &str,
    model: &str,
    address: &str,
    token: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "update printers set name = $2, model = $3, address = $4, access_token = $5
         where id = $1 and address is not null",
    )
    .bind(id)
    .bind(name.trim())
    .bind(model)
    .bind(address)
    .bind(token)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() > 0)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Removed {
    Yes,
    Missing,
    /// Jobs still point at this printer.
    HasHistory,
}

pub async fn remove(pool: &PgPool, id: Uuid) -> Result<Removed, sqlx::Error> {
    match sqlx::query("delete from printers where id = $1 and address is not null")
        .bind(id)
        .execute(pool)
        .await
    {
        Ok(done) if done.rows_affected() == 0 => Ok(Removed::Missing),
        Ok(_) => Ok(Removed::Yes),
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("23503") => {
            Ok(Removed::HasHistory)
        }
        Err(error) => Err(error),
    }
}
