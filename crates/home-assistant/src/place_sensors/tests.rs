use std::future::{Future, ready};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use prism3d_contracts::host::source_bindings_v1::{
    BindingPresence, BindingReadError, SourceBindingsAccess, bind_source_bindings,
};

use crate::observations::tests::postgres::{bind_meter, shared_database};
use crate::observations::tests::{ADDRESS, SOURCE};

use super::*;

/// Stands in for the separately tested Filament port. Its switches simulate
/// independent failures of the owner's binding reads and projection updates.
pub(crate) struct Owner {
    access: SourceBindingsAccess,
    pub(crate) state: Mutex<OwnerState>,
}

#[derive(Default)]
pub(crate) struct OwnerState {
    pub(crate) bindings: PlaceBindings,
    pub(crate) projection: Vec<PlaceReading>,
    pub(crate) binding_outage: bool,
    pub(crate) projection_outage: bool,
}

impl Owner {
    pub(crate) fn registered() -> (Arc<Self>, Places) {
        let (grant, access) = bind_source_bindings();
        let owner = Arc::new(Self {
            access,
            state: Mutex::default(),
        });
        let places = Places::Separate {
            sensors: owner.clone(),
            grant: Arc::new(grant),
        };
        (owner, places)
    }

    fn selection(source: SourceId, address: &str) {
        assert_eq!(source, SOURCE.into());
        assert_eq!(address, ADDRESS);
    }

    fn with_projection<T>(&self, change: impl FnOnce(&mut OwnerState) -> T) -> sqlx::Result<T> {
        let mut state = self.state.lock().unwrap();
        if state.projection_outage {
            return Err(sqlx::Error::PoolClosed);
        }
        Ok(change(&mut state))
    }
}

impl SourceBindings for Owner {
    fn binding_presence<'a>(
        &'a self,
        grant: &'a SourceBindingsGrant,
        source: SourceId,
    ) -> Pin<Box<dyn Future<Output = Result<BindingPresence, BindingReadError>> + Send + 'a>> {
        Box::pin(async move {
            self.access.authorize(grant)?;
            assert_eq!(source, SOURCE.into());
            let state = self.state.lock().unwrap();
            if state.binding_outage {
                Err(BindingReadError::Unavailable)
            } else if state.bindings.is_empty() {
                Ok(BindingPresence::Clear)
            } else {
                Ok(BindingPresence::Bound)
            }
        })
    }
}

impl PlaceSensors for Owner {
    fn bindings<'a>(&'a self, source: SourceId, address: &'a str) -> Query<'a, PlaceBindings> {
        Self::selection(source, address);
        let state = self.state.lock().unwrap();
        let result = if state.binding_outage {
            Err(sqlx::Error::PoolClosed)
        } else {
            Ok(state.bindings.clone())
        };
        Box::pin(ready(result))
    }

    fn publish<'a>(
        &'a self,
        source: SourceId,
        address: &'a str,
        readings: Vec<PlaceReading>,
    ) -> Query<'a, PlaceBindings> {
        Self::selection(source, address);
        Box::pin(ready(self.with_projection(|state| {
            state.projection = readings;
            state.bindings.clone()
        })))
    }

    fn reset<'a>(&'a self, source: SourceId, address: &'a str) -> Query<'a, PlaceBindings> {
        Self::selection(source, address);
        Box::pin(ready(self.with_projection(|state| {
            state.projection.clear();
            state.bindings.clone()
        })))
    }

    fn forget(&self, source: SourceId) -> Query<'_, ()> {
        assert_eq!(source, SOURCE.into());
        Box::pin(ready(
            self.with_projection(|state| state.projection.clear()),
        ))
    }
}

#[tokio::test]
async fn only_the_exact_shared_picker_selection_returns_its_assignments() {
    let database = shared_database().await;
    bind_meter(database.postgres(), ADDRESS).await;
    let source = SOURCE.into();
    let found = Places::Shared
        .bindings(&database.pool, source, ADDRESS)
        .await
        .unwrap();
    assert_eq!(found.len(), 1);
    let binding = found.iter().next().unwrap();
    assert_eq!(binding.device_id, "meter");
    let mut sensors = binding.sensors();
    assert!(
        matches!(sensors.next(), Some((crate::devices::Kind::Power, entity)) if entity == "sensor.watts")
    );
    assert!(sensors.next().is_none());
    for (source, address) in [
        (source, "http://previous.invalid"),
        (uuid::Uuid::from_u128(80).into(), ADDRESS),
    ] {
        assert!(
            Places::Shared
                .bindings(&database.pool, source, address)
                .await
                .unwrap()
                .is_empty()
        );
    }
}

#[tokio::test]
async fn only_an_omitted_owner_can_return_empty_without_checking_its_store() {
    let fixture = test_support::HostDatabase::start().await;
    let pool = &fixture.pool;
    match pool {
        Pool::Postgres(pool) => pool.close().await,
        Pool::Sqlite(pool) => pool.close().await,
    }
    let (owner, separate) = Owner::registered();
    owner.state.lock().unwrap().binding_outage = true;
    assert!(matches!(
        separate.bindings(pool, SOURCE.into(), ADDRESS).await,
        Err(sqlx::Error::PoolClosed)
    ));
    assert!(
        Places::Absent
            .bindings(pool, SOURCE.into(), ADDRESS)
            .await
            .unwrap()
            .is_empty()
    );
}
