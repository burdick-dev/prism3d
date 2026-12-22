use crate::binding::Binding;

use super::InputError;

/// Production's grant for authorized new work and byte access.
pub struct ProductionInputGrant(Binding);

/// Production's grant for existing obligations; does not depend on a human session.
///
/// ```compile_fail
/// use prism3d_contracts::projects::protected_input_v1::bind_projects_input;
/// let (_, recovery, _, projects) = bind_projects_input();
/// projects.input(&recovery).unwrap();
/// ```
pub struct ProductionRecoveryGrant(Binding);

/// Only the Projects consumer of verified Machines print associations gets this.
pub struct AssociationGrant(Binding);

/// Projects' verifier for this release's three independent scopes.
pub struct ProjectsAccess {
    input: Binding,
    recovery: Binding,
    association: Binding,
}

/// Wire the ports to the registered workflow and association consumer. Nothing
/// from another registration can authenticate; nothing here is a human grant.
#[must_use]
pub fn bind_projects_input() -> (
    ProductionInputGrant,
    ProductionRecoveryGrant,
    AssociationGrant,
    ProjectsAccess,
) {
    let input = Binding::new();
    let recovery = Binding::new();
    let association = Binding::new();
    (
        ProductionInputGrant(input.clone()),
        ProductionRecoveryGrant(recovery.clone()),
        AssociationGrant(association.clone()),
        ProjectsAccess {
            input,
            recovery,
            association,
        },
    )
}

impl ProjectsAccess {
    /// Check the new-input caller binding before checking human or input state.
    ///
    /// # Errors
    /// A different registration returns `Forbidden`.
    pub fn input(&self, grant: &ProductionInputGrant) -> Result<(), InputError> {
        check(&self.input, &grant.0)
    }

    /// Check the status/reconciliation caller binding before disclosing state.
    ///
    /// # Errors
    /// A different registration returns `Forbidden`.
    pub fn recovery(&self, grant: &ProductionRecoveryGrant) -> Result<(), InputError> {
        check(&self.recovery, &grant.0)
    }

    /// Check the association consumer binding before applying a fact.
    ///
    /// # Errors
    /// A different registration returns `Forbidden`.
    pub fn association(&self, grant: &AssociationGrant) -> Result<(), InputError> {
        check(&self.association, &grant.0)
    }
}

fn check(expected: &Binding, supplied: &Binding) -> Result<(), InputError> {
    if expected.matches(supplied) {
        Ok(())
    } else {
        Err(InputError::Forbidden)
    }
}
