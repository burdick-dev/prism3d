use chrono::DateTime;
use prism3d_contracts::observations::dryer_inputs_v1::{
    DryerInput, DryerInputBinding, DryerReplayError, DryerWriteError, DryerWriteOutcome, EnergyKwh,
    PowerReading, VERSION, Watts,
};
use sea_query::{Expr, InsertStatement, Query};
use uuid::Uuid;

use super::INPUTS;

pub(super) const EVIDENCE: [&str; 6] = [
    "input_id",
    "version",
    "observed_seconds",
    "nanos",
    "watts",
    "kwh",
];

#[derive(sqlx::FromRow)]
pub(super) struct Record {
    input_id: Uuid,
    version: i32,
    observed_seconds: i64,
    nanos: i32,
    watts: Option<f64>,
    kwh: Option<f64>,
}

fn invalid(error: impl std::fmt::Display) -> DryerReplayError {
    tracing::warn!(%error, "invalid stored dryer evidence");
    DryerReplayError::Gap
}

impl Record {
    pub(super) fn decode(self, binding: DryerInputBinding) -> Result<DryerInput, DryerReplayError> {
        let version = u16::try_from(self.version).map_err(invalid)?;
        if version != VERSION {
            return Err(DryerReplayError::InputVersion(version));
        }
        let nanos = self.nanos.try_into().map_err(invalid)?;
        let at =
            DateTime::from_timestamp(self.observed_seconds, nanos).ok_or(DryerReplayError::Gap)?;
        let power = match self.watts {
            Some(value) => PowerReading::Available(Watts::try_new(value).map_err(invalid)?),
            None => PowerReading::Unavailable,
        };
        let energy = self
            .kwh
            .map(EnergyKwh::try_new)
            .transpose()
            .map_err(invalid)?;
        DryerInput::try_new(binding, self.input_id.into(), at, power, energy).map_err(invalid)
    }

    pub(super) fn retry(self, input: DryerInput) -> Result<DryerWriteOutcome, DryerWriteError> {
        let saved = self.decode(input.binding()).map_err(|error| {
            tracing::warn!(%error, "cannot verify dryer input receipt");
            DryerWriteError::IdentityUnverifiable
        })?;
        input.check_retry(saved)
    }
}

pub(super) fn insert(id: Uuid, position: i64, input: DryerInput) -> InsertStatement {
    let watts = match input.power() {
        PowerReading::Available(value) => Some(value.get()),
        PowerReading::Unavailable => None,
    };
    Query::insert()
        .into_table(INPUTS)
        .columns(["stream_id", "position"].into_iter().chain(EVIDENCE))
        .values_panic([
            id.into(),
            position.into(),
            Uuid::from(input.id()).into(),
            i32::from(VERSION).into(),
            input.observed_at().timestamp().into(),
            Expr::val(i64::from(input.observed_at().timestamp_subsec_nanos())),
            watts.into(),
            input.energy().map(EnergyKwh::get).into(),
        ])
        .take()
}
