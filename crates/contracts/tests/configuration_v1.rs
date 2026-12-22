mod support;

use std::future::{Future, ready};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use prism3d_contracts::host::configuration_v1::{
    SourceAccess, SourceConfiguration, SourceError, SourceGrant, SourceHold, SourceId,
    SourceRevision, SourceVersion, VERSION, bind_source_configuration,
};
use uuid::Uuid;

use support::resolve;

struct Guard(Arc<AtomicBool>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct Config {
    access: SourceAccess,
    available: bool,
    current: Option<SourceVersion>,
    fence: Arc<AtomicBool>,
}

fn version(revision: u128) -> SourceVersion {
    SourceVersion {
        source: Uuid::from_u128(1).into(),
        revision: Uuid::from_u128(revision).into(),
    }
}

fn fixture() -> (SourceGrant, Config) {
    let (grant, access) = bind_source_configuration();
    (
        grant,
        Config {
            access,
            available: true,
            current: Some(version(2)),
            fence: Arc::default(),
        },
    )
}

impl Config {
    fn read(&self, grant: &SourceGrant) -> Result<Option<SourceVersion>, SourceError> {
        self.access.authorize(grant)?;
        if self.available {
            Ok(self.current)
        } else {
            Err(SourceError::Unavailable)
        }
    }

    fn fence(&self) -> Result<Guard, SourceError> {
        self.fence
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .map(|_| Guard(self.fence.clone()))
            .map_err(|_| SourceError::Unavailable)
    }

    fn reconfigure(&mut self, current: Option<SourceVersion>) -> Result<(), SourceError> {
        let _guard = self.fence()?;
        self.current = current;
        Ok(())
    }
}

impl SourceConfiguration for Config {
    fn current_source<'a>(
        &'a self,
        grant: &'a SourceGrant,
    ) -> Pin<Box<dyn Future<Output = Result<Option<SourceVersion>, SourceError>> + Send + 'a>> {
        Box::pin(ready(self.read(grant)))
    }

    fn hold_source<'a>(
        &'a self,
        grant: &'a SourceGrant,
        expected: SourceVersion,
    ) -> Pin<Box<dyn Future<Output = Result<SourceHold, SourceError>> + Send + 'a>> {
        Box::pin(ready((|| {
            self.access.authorize(grant)?;
            let guard = self.fence()?;
            if self.read(grant)? != Some(expected) {
                return Err(SourceError::Changed);
            }
            Ok(SourceHold::from_guard(guard))
        })()))
    }
}

#[test]
fn v1_is_nonsecret_and_absence_is_not_failure() {
    let (grant, mut config) = fixture();
    let reader: &dyn SourceConfiguration = &config;
    let SourceVersion { source, revision } =
        resolve(reader.current_source(&grant)).unwrap().unwrap();
    let _: (SourceId, SourceRevision) = (source, revision);
    assert_eq!(VERSION, 1_u16);
    assert_eq!(Uuid::from(source), Uuid::from_u128(1));
    assert_eq!(Uuid::from(revision), Uuid::from_u128(2));
    config.reconfigure(None).unwrap();
    assert_eq!(resolve(config.current_source(&grant)), Ok(None));
    let (other, _) = bind_source_configuration();
    config.available = false;
    assert_eq!(
        resolve(config.current_source(&other)),
        Err(SourceError::Forbidden)
    );
    assert_eq!(
        resolve(config.current_source(&grant)),
        Err(SourceError::Unavailable)
    );
    assert!(matches!(
        resolve(config.hold_source(&other, version(2))),
        Err(SourceError::Forbidden)
    ));
    assert!(matches!(
        resolve(config.hold_source(&grant, version(2))),
        Err(SourceError::Unavailable)
    ));
}

#[test]
fn source_change_is_fenced_before_and_after_local_binding_commit() {
    let (grant, mut config) = fixture();
    let expected = resolve(config.current_source(&grant)).unwrap().unwrap();
    let hold = resolve(config.hold_source(&grant, expected)).unwrap();
    assert_eq!(
        config.reconfigure(Some(version(3))),
        Err(SourceError::Unavailable)
    );
    // A binding transaction commits or rolls back here, before releasing its hold.
    drop(hold);
    config.reconfigure(Some(version(3))).unwrap();
    // Same source, new revision (for example a credential rotation).
    let denied = resolve(config.hold_source(&grant, expected)).err().unwrap();
    match denied {
        SourceError::Changed => {}
        SourceError::Forbidden | SourceError::Unavailable => panic!("old revision was not checked"),
    }
    // An error drops the guard. Removal cannot result in a successful old hold.
    config.reconfigure(None).unwrap();
    assert!(matches!(
        resolve(config.hold_source(&grant, version(3))),
        Err(SourceError::Changed)
    ));
}
