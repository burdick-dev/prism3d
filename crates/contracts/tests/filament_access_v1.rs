mod support;

use std::future::{Future, ready};
use std::pin::Pin;

use prism3d_contracts::host::filament_access_v1::{
    FilamentAccess, FilamentAccessError, FilamentAccessGrant, FilamentPublicApi, PublicApiPolicy,
    VERSION, bind_filament_access,
};

use support::resolve;

struct Host {
    access: FilamentAccess,
    required_sign_in: Option<bool>,
}

impl Host {
    fn read(&self, grant: &FilamentAccessGrant) -> Result<PublicApiPolicy, FilamentAccessError> {
        self.access.authorize(grant)?;
        match self.required_sign_in {
            Some(true) => Ok(PublicApiPolicy::Offered),
            Some(false) => Ok(PublicApiPolicy::NotOffered),
            None => Err(FilamentAccessError::Unavailable),
        }
    }
}

impl FilamentPublicApi for Host {
    fn public_api_policy<'a>(
        &'a self,
        grant: &'a FilamentAccessGrant,
    ) -> Pin<Box<dyn Future<Output = Result<PublicApiPolicy, FilamentAccessError>> + Send + 'a>>
    {
        Box::pin(ready(self.read(grant)))
    }
}

#[test]
fn a_foreign_registration_cannot_learn_even_if_policy_is_readable() {
    let (grant, access) = bind_filament_access();
    let (foreign, _) = bind_filament_access();
    let host = Host {
        access,
        required_sign_in: None,
    };
    let policy: &dyn FilamentPublicApi = &host;
    assert_eq!(
        resolve(policy.public_api_policy(&foreign)),
        Err(FilamentAccessError::Forbidden)
    );
    assert_eq!(
        resolve(policy.public_api_policy(&grant)),
        Err(FilamentAccessError::Unavailable)
    );
}

#[test]
fn an_open_workshop_refuses_integration_access_and_required_sign_in_restores_it() {
    assert_eq!(VERSION, 1_u16);
    let (grant, access) = bind_filament_access();
    let mut host = Host {
        access,
        required_sign_in: Some(true),
    };
    assert_eq!(
        resolve(host.public_api_policy(&grant)),
        Ok(PublicApiPolicy::Offered)
    );
    host.required_sign_in = None;
    assert_eq!(
        resolve(host.public_api_policy(&grant)),
        Err(FilamentAccessError::Unavailable)
    );
    host.required_sign_in = Some(false);
    assert_eq!(
        resolve(host.public_api_policy(&grant)),
        Ok(PublicApiPolicy::NotOffered)
    );
    host.required_sign_in = Some(true);
    assert_eq!(
        resolve(host.public_api_policy(&grant)),
        Ok(PublicApiPolicy::Offered)
    );
}
