use crate::binding::Binding;
use crate::machines::dispatch_v1::ProductionStoreId;

use super::{JournalError, ReservationReader, WorkflowClosureReader};

pub struct MachinesReservationGrant(Binding);
pub struct ProjectsClosureGrant(Binding);

/// A verifier is bound to one typed reader at composition.
pub struct ReservationAccess<Reader: ?Sized> {
    binding: Binding,
    production: ProductionStoreId,
    reader: std::marker::PhantomData<fn() -> Reader>,
}

pub fn bind_machines_reservation(
    production: ProductionStoreId,
) -> (
    MachinesReservationGrant,
    ReservationAccess<dyn ReservationReader>,
) {
    let access: ReservationAccess<dyn ReservationReader> = ReservationAccess::new(production);
    (MachinesReservationGrant(access.binding.clone()), access)
}

pub fn bind_projects_closure(
    production: ProductionStoreId,
) -> (
    ProjectsClosureGrant,
    ReservationAccess<dyn WorkflowClosureReader>,
) {
    let access: ReservationAccess<dyn WorkflowClosureReader> = ReservationAccess::new(production);
    (ProjectsClosureGrant(access.binding.clone()), access)
}

impl<Reader: ?Sized> ReservationAccess<Reader> {
    fn new(production: ProductionStoreId) -> Self {
        Self {
            binding: Binding::new(),
            production,
            reader: std::marker::PhantomData,
        }
    }

    fn verify(&self, binding: &Binding, store: ProductionStoreId) -> Result<(), JournalError> {
        if self.binding.matches(binding) && self.production == store {
            Ok(())
        } else {
            Err(JournalError::Forbidden)
        }
    }
}

impl ReservationAccess<dyn ReservationReader> {
    /// # Errors
    /// Refuses a foreign binding or store.
    pub fn authorize(
        &self,
        grant: &MachinesReservationGrant,
        store: ProductionStoreId,
    ) -> Result<(), JournalError> {
        self.verify(&grant.0, store)
    }
}

impl ReservationAccess<dyn WorkflowClosureReader> {
    /// # Errors
    /// Refuses a foreign binding or store.
    pub fn authorize(
        &self,
        grant: &ProjectsClosureGrant,
        store: ProductionStoreId,
    ) -> Result<(), JournalError> {
        self.verify(&grant.0, store)
    }
}
