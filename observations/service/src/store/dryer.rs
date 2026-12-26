//! One receipt and replay row per validated projection, independent of graph history.

mod record;

use std::num::NonZeroU32;

use prism3d_contracts::observations::dryer_inputs_v1::{
    AuthorizedDryerInputScope, CommittedDryerInput, DryerInput, DryerInputBinding,
    DryerInputCursor, DryerInputPage, DryerInputScope, DryerInputWindow, DryerReplayError,
    DryerWriteError, DryerWriteOutcome, VERSION,
};
use sea_query::{Expr, ExprTrait, InsertStatement, OnConflict, Query, Returning, SelectStatement};
use uuid::Uuid;

use super::write::Error;
use super::{Failure, INPUTS, Journal, Mode, STREAMS, Store, journal_totals, read, write};
use record::{EVIDENCE, Record};

// Capabilities and the common source generation are fixed by DryerInputBinding.
// The observation interval filters visible positions, not receipt identity.
fn assignment(binding: DryerInputBinding) -> Vec<(&'static str, Uuid)> {
    let power = binding.power();
    let mut fields = vec![
        ("source", power.series.source.into()),
        ("generation", power.series.generation.into()),
        ("place", binding.place().into()),
        ("power_revision", power.revision.into()),
        ("power_device", power.series.device.into()),
        ("power_channel", power.series.channel.into()),
    ];
    if let Some(energy) = binding.energy() {
        fields.extend([
            ("energy_revision", energy.revision.into()),
            ("energy_device", energy.series.device.into()),
            ("energy_channel", energy.series.channel.into()),
        ]);
    }
    fields
}

fn stream(binding: DryerInputBinding) -> SelectStatement {
    let mut query = Query::select();
    query.from(STREAMS);
    for (name, value) in assignment(binding) {
        query.and_where(Expr::col(name).eq(value));
    }
    if binding.energy().is_none() {
        query.and_where(Expr::col("energy_revision").is_null());
    }
    query
}

fn advance(binding: DryerInputBinding) -> InsertStatement {
    let fields = assignment(binding);
    let columns = fields.iter().map(|&(name, _)| name);
    let mut conflict = OnConflict::columns(columns.clone());
    if binding.energy().is_none() {
        conflict.target_and_where(Expr::col("energy_revision").is_null());
    }
    conflict.value("tail", Expr::col((STREAMS, "tail")).add(1_i64));
    Query::insert()
        .into_table(STREAMS)
        .columns(columns.chain(["id", "tail"]))
        .values_panic(
            fields
                .iter()
                .map(|&(_, value)| Expr::val(value))
                .chain([Expr::val(Uuid::new_v4()), Expr::val(1_i64)]),
        )
        .on_conflict(conflict)
        .returning(Returning::new().columns(["id", "tail"]))
        .take()
}

fn totals(binding: DryerInputBinding) -> SelectStatement {
    journal_totals(stream(binding), INPUTS, "stream_id")
}

fn scoped(scope: DryerInputScope) -> SelectStatement {
    let mut rows = Query::select();
    rows.from(INPUTS)
        .and_where(Expr::col("stream_id").in_subquery(stream(scope.binding()).column("id").take()));
    read::in_interval(rows, scope.from(), scope.until())
}

impl Store {
    pub(crate) async fn submit_dryer(
        &self,
        input: DryerInput,
    ) -> Result<DryerWriteOutcome, DryerWriteError> {
        self.publish(input)
            .await
            .map_err(|error| error.reason(DryerWriteError::Unavailable))
    }

    async fn publish(
        &self,
        input: DryerInput,
    ) -> Result<DryerWriteOutcome, Error<DryerWriteError>> {
        let binding = input.binding();
        let power = binding.power().series;
        with_backend!(self.begin(Mode::Write).await?, |mut tx, builder| {
            let fence = write::fence(power.source, power.generation, true);
            if execute!(tx, builder, fence) != 1 {
                return Err(Error::Refused(DryerWriteError::StaleSource));
            }
            let (id, position): (Uuid, i64) = fetch!(tx, builder, advance(binding), fetch_one);
            let prior = Query::select()
                .columns(EVIDENCE)
                .from(INPUTS)
                .and_where(Expr::col("stream_id").eq(id))
                .and_where(Expr::col("input_id").eq(Uuid::from(input.id())))
                .take();
            let saved: Option<Record> = fetch!(tx, builder, prior, fetch_optional);
            if let Some(saved) = saved {
                tx.rollback().await?;
                return saved.retry(input).map_err(Error::Refused);
            }
            let journal: Journal = fetch!(tx, builder, totals(binding), fetch_one);
            if !journal.complete_through(position - 1) {
                tx.rollback().await?;
                return Err(Error::Refused(DryerWriteError::IdentityUnverifiable));
            }
            execute!(tx, builder, record::insert(id, position, input));
            tx.commit().await?;
        });
        Ok(DryerWriteOutcome::Committed)
    }

    pub(crate) async fn replay_dryer(
        &self,
        authorized: AuthorizedDryerInputScope,
        after: Option<DryerInputCursor>,
        limit: NonZeroU32,
    ) -> Result<DryerInputPage, DryerReplayError> {
        let scope = authorized.scope();
        let mut window = DryerInputWindow {
            reader: authorized.reader(),
            scope,
            history: Uuid::from(self.history.installation).into(),
            timeline: Uuid::from(self.history.timeline).into(),
            floor: 0,
            tail: u64::MAX,
        };
        let start = window.resume_after(authorized, after)?;
        if start > i64::MAX.unsigned_abs() {
            return Err(DryerReplayError::Ahead);
        }
        let (tail, floor, rows) = self
            .page::<Record>(
                totals(scope.binding()),
                scoped(scope),
                &EVIDENCE,
                start,
                limit.get().into(),
            )
            .await
            .map_err(|error| match error {
                Failure::Diverged => DryerReplayError::DifferentHistory,
                Failure::Database(cause) => {
                    tracing::warn!(error = %cause, "dryer replay failed");
                    DryerReplayError::Unavailable
                }
            })?
            .ok_or(DryerReplayError::Gap)?;
        window.tail = tail.unsigned_abs();
        window.floor = floor.unsigned_abs();
        window.resume_after(authorized, after)?;
        let mut inputs = Vec::with_capacity(rows.len());
        for (position, row) in (start + 1..).zip(rows) {
            inputs.push(CommittedDryerInput {
                position,
                version: VERSION,
                input: row.decode(scope.binding())?,
            });
        }
        DryerInputPage::checked(authorized, window, after, limit, inputs)
    }
}
