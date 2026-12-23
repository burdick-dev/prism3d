mod support;

use std::future::{Future, ready};
use std::pin::Pin;

use prism3d_contracts::host::configuration_v1::SourceId;
use prism3d_contracts::host::source_bindings_v1::{
    BindingCheck, BindingOwner, BindingPresence, BindingReadError, SourceBindingChecks,
    SourceBindings, SourceBindingsAccess, SourceBindingsGrant, SourceChange, SourceChangeError,
    VERSION, bind_source_bindings,
};
use uuid::Uuid;

use support::resolve;

struct Bindings {
    access: SourceBindingsAccess,
    saved: Option<SourceId>,
    online: bool,
}

impl SourceBindings for Bindings {
    fn binding_presence<'a>(
        &'a self,
        grant: &'a SourceBindingsGrant,
        source: SourceId,
    ) -> Pin<Box<dyn Future<Output = Result<BindingPresence, BindingReadError>> + Send + 'a>> {
        Box::pin(ready(self.access.authorize(grant).and_then(|()| {
            if !self.online {
                Err(BindingReadError::Unavailable)
            } else if self.saved == Some(source) {
                Ok(BindingPresence::Bound)
            } else {
                Ok(BindingPresence::Clear)
            }
        })))
    }
}

fn source(value: u128) -> SourceId {
    Uuid::from_u128(value).into()
}

fn owner(saved: Option<SourceId>) -> (Bindings, SourceBindingsGrant) {
    let (grant, access) = bind_source_bindings();
    (
        Bindings {
            access,
            saved,
            online: true,
        },
        grant,
    )
}

fn installed<'a>(port: &'a dyn SourceBindings, grant: &'a SourceBindingsGrant) -> BindingCheck<'a> {
    BindingCheck::Installed { port, grant }
}

#[test]
fn only_the_registered_host_grant_can_check_an_owners_bindings() {
    assert_eq!(VERSION, 1_u16);
    let (mut filament, grant) = owner(Some(source(1)));
    let (_, foreign) = owner(None);
    filament.online = false;
    assert_eq!(
        resolve(filament.binding_presence(&foreign, source(1))),
        Err(BindingReadError::Forbidden)
    );
    assert_eq!(
        resolve(filament.binding_presence(&grant, source(1))),
        Err(BindingReadError::Unavailable)
    );
}

#[test]
fn a_machines_binding_blocks_removal_and_replacement_but_not_rotation() {
    let (machines, grant) = owner(Some(source(1)));
    let check = |change| {
        resolve(
            SourceBindingChecks {
                machines: installed(&machines, &grant),
                filament: BindingCheck::Omitted,
            }
            .check(source(1), change),
        )
    };
    assert_eq!(check(SourceChange::RotateCredentials), Ok(()));
    for change in [SourceChange::Remove, SourceChange::Replace] {
        assert_eq!(
            check(change),
            Err(SourceChangeError::Bound(BindingOwner::Machines))
        );
    }
}

#[test]
fn standalone_filament_blocks_removal_of_its_current_source_not_replacement() {
    let (filament, grant) = owner(Some(source(1)));
    let check = |current, change| {
        resolve(
            SourceBindingChecks {
                machines: BindingCheck::Omitted,
                filament: installed(&filament, &grant),
            }
            .check(current, change),
        )
    };
    assert_eq!(
        check(source(1), SourceChange::Remove),
        Err(SourceChangeError::Bound(BindingOwner::Filament))
    );
    assert_eq!(check(source(1), SourceChange::Replace), Ok(()));
    assert_eq!(check(source(2), SourceChange::Remove), Ok(()));
}

#[test]
fn an_outage_is_not_an_omitted_owner_or_proof_that_no_binding_exists() {
    let (mut filament, grant) = owner(Some(source(1)));
    let removal = |filament: &Bindings| {
        resolve(
            SourceBindingChecks {
                machines: BindingCheck::Omitted,
                filament: installed(filament, &grant),
            }
            .check(source(1), SourceChange::Remove),
        )
    };
    filament.online = false;
    assert_eq!(
        removal(&filament),
        Err(SourceChangeError::Unverified {
            owner: BindingOwner::Filament,
            error: BindingReadError::Unavailable,
        })
    );
    filament.online = true;
    assert_eq!(
        removal(&filament),
        Err(SourceChangeError::Bound(BindingOwner::Filament))
    );
    filament.saved = None;
    assert_eq!(removal(&filament), Ok(()));
}

#[test]
fn a_miswired_owner_cannot_be_treated_as_clear() {
    let (machines, _) = owner(None);
    let (_, foreign) = owner(None);
    assert_eq!(
        resolve(
            SourceBindingChecks {
                machines: installed(&machines, &foreign),
                filament: BindingCheck::Omitted,
            }
            .check(source(1), SourceChange::Replace)
        ),
        Err(SourceChangeError::Unverified {
            owner: BindingOwner::Machines,
            error: BindingReadError::Forbidden,
        })
    );
}
