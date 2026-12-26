use chrono::DateTime;
use prism3d_contracts::observations::measurements_v1::{
    Finite, Observation, Quality, Reading, Series,
};
use sea_query::{Expr, InsertStatement, Query};
use uuid::Uuid;

use super::SAMPLES;

pub(super) const EVIDENCE: [&str; 6] = [
    "observation_id",
    "observed_seconds",
    "nanos",
    "quality",
    "value",
    "target",
];

#[derive(sqlx::FromRow)]
pub(super) struct Record {
    observation_id: Uuid,
    observed_seconds: i64,
    nanos: i32,
    quality: String,
    value: Option<f64>,
    target: Option<f64>,
}

impl Record {
    pub(super) fn decode(self, series: Series) -> Option<Observation> {
        let observed_at =
            DateTime::from_timestamp(self.observed_seconds, self.nanos.try_into().ok()?)?;
        let reading = match (self.quality.as_str(), self.value, self.target) {
            ("unavailable", None, None) => Reading::Unavailable,
            (quality, Some(value), target) => Reading::Available {
                value: Finite::new(value)?,
                target: match target {
                    Some(target) => Some(Finite::new(target)?),
                    None => None,
                },
                quality: match quality {
                    "measured" => Quality::Measured,
                    "estimated" => Quality::Estimated,
                    _ => return None,
                },
            },
            _ => return None,
        };
        Some(Observation {
            series,
            id: self.observation_id.into(),
            observed_at,
            reading,
        })
    }
}

pub(super) fn insert(series_id: Uuid, position: i64, input: Observation) -> InsertStatement {
    let (quality, value, target) = match input.reading {
        Reading::Unavailable => ("unavailable", None, None),
        Reading::Available {
            value,
            target,
            quality,
        } => {
            let name = match quality {
                Quality::Measured => "measured",
                Quality::Estimated => "estimated",
            };
            (name, Some(value.get()), target.map(Finite::get))
        }
    };
    Query::insert()
        .into_table(SAMPLES)
        .columns(["series_id", "position"].into_iter().chain(EVIDENCE))
        .values_panic([
            series_id.into(),
            position.into(),
            Uuid::from(input.id).into(),
            input.observed_at.timestamp().into(),
            Expr::val(i64::from(input.observed_at.timestamp_subsec_nanos())),
            quality.into(),
            value.into(),
            target.into(),
        ])
        .take()
}
