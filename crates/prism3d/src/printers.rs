use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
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
        let handle = tokio::spawn(async move {
            loop {
                let update = match moonraker::status(&http, &address, token.as_deref()).await {
                    Ok(status) => status,
                    Err(()) => moonraker::PrinterStatus {
                        state: "unavailable".to_string(),
                        job_state: None,
                        job_name: None,
                        job_progress: None,
                        temperatures: Some(moonraker::Temperatures {
                            nozzle: None,
                            bed: None,
                        }),
                    },
                };
                let _ = sqlx::query(
                    "update printers
                     set status = $2, job_state = $3, job_name = $4, job_progress = $5,
                         nozzle_temp = CASE WHEN $6 THEN $7 ELSE nozzle_temp END,
                         bed_temp = CASE WHEN $6 THEN $8 ELSE bed_temp END
                     where id = $1",
                )
                .bind(id)
                .bind(&update.state)
                .bind(&update.job_state)
                .bind(&update.job_name)
                .bind(update.job_progress)
                .bind(update.temperatures.is_some())
                .bind(update.temperatures.as_ref().and_then(|temps| temps.nozzle))
                .bind(update.temperatures.as_ref().and_then(|temps| temps.bed))
                .execute(&pool)
                .await;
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
}

pub async fn list(pool: &PgPool) -> Result<Vec<Printer>, sqlx::Error> {
    sqlx::query_as(
        "select id, name, address, status, job_state, job_name, job_progress,
                nozzle_temp, bed_temp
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
) -> Result<Uuid, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "insert into printers (id, name, protocol, address, access_token, status)
         values ($1, $2, 'moonraker', $3, $4, 'connected')",
    )
    .bind(id)
    .bind(name.trim())
    .bind(address)
    .bind(token)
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
