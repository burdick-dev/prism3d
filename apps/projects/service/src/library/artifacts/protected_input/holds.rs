use prism3d_contracts::projects::protected_input_v1::{
    ExecutionState, Hold as ScopedHold, HoldId, HoldStatus, InputError, Preparation, Prepared,
    RequestState,
};
use sqlx::PgTransaction;
use uuid::Uuid;

use super::database_failure;
use crate::retention::State;

#[derive(PartialEq, sqlx::FromRow)]
struct Binding {
    artifact_id: Uuid,
    profile_id: Uuid,
    input_request: Option<Uuid>,
    input_store: Uuid,
    input_generation: Uuid,
    input_digest: Vec<u8>,
    input_size: i64,
}

#[derive(sqlx::FromRow)]
struct Saved {
    #[sqlx(flatten)]
    binding: Binding,
    state: State,
}

struct Hold {
    id: Uuid,
    binding: Binding,
    state: Option<State>,
}

impl Hold {
    async fn exact(
        tx: &mut PgTransaction<'_>,
        hold: ScopedHold,
        artifact_id: Uuid,
    ) -> Result<Self, InputError> {
        let (id, input_request) = match hold.id {
            HoldId::Request(request) => (request.into(), None),
            HoldId::Execution { request, execution } => (execution.into(), Some(request.into())),
        };
        let input = hold.input;
        let input_size = i64::try_from(input.original.size.0.get()).map_err(|error| {
            tracing::debug!(%error, "Protected input length does not fit in the store");
            InputError::Conflict
        })?;
        let binding = Binding {
            artifact_id,
            profile_id: input.submitter.into(),
            input_request,
            input_store: input.history.store.into(),
            input_generation: input.history.generation.into(),
            input_digest: input.original.digest.0.to_vec(),
            input_size,
        };
        Self::read(tx, id, binding).await
    }

    async fn read(
        tx: &mut PgTransaction<'_>,
        id: Uuid,
        binding: Binding,
    ) -> Result<Self, InputError> {
        let saved = sqlx::query_as::<_, Saved>(
            "select artifact_id, profile_id, input_request, input_store, input_generation,
                    input_digest, input_size, state
             from project_production_references
             where input_id=$1 and (input_request is not null)=$2 for update",
        )
        .bind(id)
        .bind(binding.input_request.is_some())
        .fetch_optional(&mut **tx)
        .await
        .map_err(database_failure)?;
        let state = match saved {
            Some(saved) if binding == saved.binding => Some(saved.state),
            Some(saved) if saved.binding.profile_id != binding.profile_id => {
                return Err(InputError::Forbidden);
            }
            Some(saved)
                if saved.binding.input_store != binding.input_store
                    || saved.binding.input_generation != binding.input_generation =>
            {
                return Err(InputError::HistoryChanged);
            }
            Some(_) => return Err(InputError::Conflict),
            None => None,
        };
        Ok(Self { id, binding, state })
    }

    async fn acquire(self, tx: &mut PgTransaction<'_>) -> Result<State, InputError> {
        if let Some(state) = self.state {
            return Ok(state);
        }
        let binding = self.binding;
        // The artifact lock serializes exact retries. If another artifact
        // claimed this ID since the lookup, never adopt that other binding.
        sqlx::query_scalar(
            "insert into project_production_references
             (id, artifact_id, profile_id, input_id, input_request, input_store,
              input_generation, input_digest, input_size)
             values (gen_random_uuid(),$1,$2,$3,$4,$5,$6,$7,$8)
             on conflict do nothing returning state",
        )
        .bind(binding.artifact_id)
        .bind(binding.profile_id)
        .bind(self.id)
        .bind(binding.input_request)
        .bind(binding.input_store)
        .bind(binding.input_generation)
        .bind(binding.input_digest)
        .bind(binding.input_size)
        .fetch_optional(&mut **tx)
        .await
        .map_err(database_failure)?
        .ok_or(InputError::Conflict)
    }
}

pub(super) async fn status(
    tx: &mut PgTransaction<'_>,
    hold: ScopedHold,
    artifact_id: Uuid,
) -> Result<Option<HoldStatus>, InputError> {
    let saved = Hold::exact(tx, hold, artifact_id).await?;
    let Some(state) = saved.state else {
        return Ok(None);
    };
    Ok(Some(match hold.id {
        HoldId::Request(_) => HoldStatus::Request(request_state(state)?),
        HoldId::Execution { .. } => HoldStatus::Execution(execution_state(state)),
    }))
}

pub(super) struct Acquisition {
    request: Hold,
    execution: Option<Hold>,
}

impl Acquisition {
    pub(super) async fn read(
        tx: &mut PgTransaction<'_>,
        preparation: Preparation,
        artifact_id: Uuid,
    ) -> Result<Self, InputError> {
        let request = Hold::exact(tx, preparation.request_hold(), artifact_id).await?;
        let execution = match preparation.execution_hold() {
            Some(hold) => Some(Hold::exact(tx, hold.into(), artifact_id).await?),
            None => None,
        };
        if request.state == Some(State::Released)
            && execution.as_ref().is_some_and(|hold| hold.state.is_none())
        {
            return Err(InputError::Conflict);
        }
        Ok(Self { request, execution })
    }

    pub(super) fn needs_verification(&self) -> bool {
        self.request.state.is_none()
            || self
                .execution
                .as_ref()
                .is_some_and(|hold| hold.state.is_none())
    }

    pub(super) async fn acquire(self, tx: &mut PgTransaction<'_>) -> Result<Prepared, InputError> {
        let request = request_state(self.request.acquire(tx).await?)?;
        let execution = match self.execution {
            Some(hold) => Some(execution_state(hold.acquire(tx).await?)),
            None => None,
        };
        Ok(Prepared { request, execution })
    }
}

fn request_state(state: State) -> Result<RequestState, InputError> {
    match state {
        State::Pending => Ok(RequestState::Pending),
        State::Released => Ok(RequestState::Released),
        State::Live | State::Uncertain | State::Printed => Err(InputError::Conflict),
    }
}

fn execution_state(state: State) -> ExecutionState {
    match state {
        State::Pending => ExecutionState::Pending,
        State::Live => ExecutionState::Live,
        State::Uncertain => ExecutionState::Uncertain,
        State::Released => ExecutionState::Released,
        State::Printed => ExecutionState::Printed,
    }
}
