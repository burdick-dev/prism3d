use std::ops::Deref;

use prism3d_contracts::storage::objects_v1::{LocationId, LocationVerifier, Operation, OwnerGrant};

use super::LocalObjects;
use crate::registry::LocalRegistry;

impl<R: Deref<Target = LocalRegistry> + Send + Sync> LocationVerifier for LocalObjects<R> {
    fn check_location<'a>(
        &'a self,
        grant: &'a OwnerGrant,
        location: LocationId,
    ) -> Operation<'a, ()> {
        Box::pin(Self::check_location(self, grant, location))
    }
}
