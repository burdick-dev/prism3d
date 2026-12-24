use chrono::{DateTime, SecondsFormat, TimeDelta, Timelike, Utc};
use filament_service::Database;
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::sensors;
use crate::support::{BASIC_RED, Service};

pub(super) enum Sample {
    Watts(i64, f64),
    Kwh(i64, f64),
    Temperature(i64, f64, &'static str),
    Unavailable(i64),
}

pub(super) struct Dryer {
    pub service: Service,
    pub code: String,
    pub path: String,
    now: DateTime<Utc>,
}

pub(super) fn config() -> Value {
    json!({"start_watts":40.0, "standby_watts":3.0, "start_seconds":10, "stop_seconds":20})
}

pub(super) fn sqlite_time(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::Micros, true)
}

impl Dryer {
    pub async fn new(service: Service) -> Self {
        let dryer = Self::without_ha(service).await;
        // Publish a source after startup without starting a competing HA monitor.
        sqlx::query(
            "insert into home_assistant_connection (url, source_id, access_token)
             values ('http://127.0.0.1:1', $1, 'fixture-only')",
        )
        .bind(Uuid::new_v4())
        .execute(&dryer.service.host_pool)
        .await
        .unwrap();
        dryer
    }

    pub async fn without_ha(service: Service) -> Self {
        let (status, place) = service
            .post(
                "/api/filament/places",
                json!({"kind":"dryer", "name":"Test dryer"}),
            )
            .await;
        assert_eq!(status, 201, "{place}");
        let code = place["code"].as_str().unwrap().to_owned();
        Self {
            service,
            path: format!("/api/filament/automatic-drying/{code}"),
            code,
            now: Utc::now().with_nanosecond(0).unwrap(),
        }
    }

    pub async fn bind(&self, entities: Value) {
        let source: Value = sqlx::query_scalar(
            "select jsonb_build_object('source', url, 'source_id', source_id)
             from home_assistant_connection",
        )
        .fetch_one(&self.service.host_pool)
        .await
        .unwrap();
        let mut form = sensors::binding(&source);
        form["entities"] = entities;
        let path = format!("/api/filament/place-climate/{}", self.code);
        let (status, body) = self.service.send(Method::PUT, &path, Some(form)).await;
        assert_eq!(status, 200, "{body}");
    }

    pub async fn spool(&self, place: Option<&str>) -> String {
        self.service
            .add(json!({
                "color_id": BASIC_RED, "starting_weight_grams": 1000,
                "bought_as": "spool", "place": place
            }))
            .await
    }

    pub async fn enable(&self) {
        self.bind(json!({"power":"sensor.watts", "energy":"sensor.energy"}))
            .await;
        let (status, body) = self
            .service
            .send(Method::PUT, &self.path, Some(config()))
            .await;
        assert_eq!(status, 204, "{body}");
        // This fixture has one dryer. Put its setup and initial contents before the trace.
        for query in [
            "update dryer_settings set enabled_at = $1",
            "update dryer_visits set arrived_at = $1",
        ] {
            crate::owner_sql!(
                &self.service.pool,
                |time| sqlx::query(sqlx::AssertSqlSafe(query)).bind(time(self.at(-300))),
                execute
            )
            .unwrap();
        }
    }

    pub fn at(&self, seconds: i64) -> DateTime<Utc> {
        self.now + TimeDelta::seconds(seconds)
    }

    // Replay a trace atomically so the worker cannot time out a backdated, partial batch.
    pub async fn publish(&self, samples: &[Sample]) {
        let source: Uuid = sqlx::query_scalar("select source_id from home_assistant_connection")
            .fetch_one(&self.service.host_pool)
            .await
            .unwrap();
        macro_rules! replay {
            ($begin:expr, $time:expr) => {{
                let mut tx = $begin.await.expect("begin trace replay");
                for sample in samples {
                    let (at, role, value, unit) = match *sample {
                        Sample::Watts(at, w) => (at, "power", Some(w), Some("W")),
                        Sample::Kwh(at, kwh) => (at, "energy", Some(kwh), Some("kWh")),
                        Sample::Temperature(at, t, unit) => {
                            (at, "temperature", Some(t), Some(unit))
                        }
                        Sample::Unavailable(at) => (at, "power", None, None),
                    };
                    let written = sqlx::query(
                        "insert into place_sensor_observations
                             (place_id, revision, role, entity_id, source_id, value, unit, observed_at)
                         select b.place_id, b.revision, $1,
                                case $1 when 'power' then b.power when 'energy' then b.energy
                                        when 'temperature' then b.temperature end,
                                b.source_id, $2, $3, $4
                         from place_climate_bindings b
                         join places p on p.id=b.place_id where p.code=$5 and b.source_id=$6
                         on conflict (place_id, role) do update set
                             value=excluded.value, unit=excluded.unit, observed_at=excluded.observed_at",
                    )
                    .bind(role)
                    .bind(value)
                    .bind(unit)
                    .bind(($time)(self.at(at)))
                    .bind(&self.code)
                    .bind(source)
                    .execute(&mut *tx)
                    .await
                    .expect("publish an observation");
                    assert_eq!(written.rows_affected(), 1);
                }
                tx.commit().await.expect("commit trace replay");
            }};
        }
        match &self.service.pool {
            Database::Postgres(pool) => replay!(pool.begin(), std::convert::identity),
            Database::Sqlite(pool) => replay!(pool.begin_with("BEGIN IMMEDIATE"), sqlite_time),
        }
    }
}
