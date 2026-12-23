use std::ops::Deref;

use prism3d_contracts::storage::objects_v1::{
    ByteRange, ByteStream, ManagedObjects, ObjectRef, Operation, OwnerGrant, ReleaseRequest,
    WriteId, WriteRequest, WriteStatus,
};

use super::LocalObjects;
use crate::registry::LocalRegistry;

impl<R: Deref<Target = LocalRegistry> + Send + Sync> ManagedObjects for LocalObjects<R> {
    fn reserve<'a>(
        &'a self,
        grant: &'a OwnerGrant,
        request: WriteRequest,
    ) -> Operation<'a, WriteStatus> {
        Box::pin(Self::reserve(self, grant, request))
    }

    fn stage<'a>(
        &'a self,
        grant: &'a OwnerGrant,
        id: WriteId,
        bytes: &'a mut dyn ByteStream,
    ) -> Operation<'a, ()> {
        Box::pin(Self::stage(self, grant, id, bytes))
    }

    fn verify<'a>(&'a self, grant: &'a OwnerGrant, id: WriteId) -> Operation<'a, ()> {
        Box::pin(Self::verify(self, grant, id))
    }

    fn publish<'a>(&'a self, grant: &'a OwnerGrant, id: WriteId) -> Operation<'a, ObjectRef> {
        Box::pin(Self::publish(self, grant, id))
    }

    fn write_status<'a>(
        &'a self,
        grant: &'a OwnerGrant,
        id: WriteId,
    ) -> Operation<'a, WriteStatus> {
        Box::pin(Self::write_status(self, grant, id))
    }

    fn abandon<'a>(&'a self, grant: &'a OwnerGrant, id: WriteId) -> Operation<'a, ()> {
        Box::pin(Self::abandon(self, grant, id))
    }

    fn open_range<'a>(
        &'a self,
        grant: &'a OwnerGrant,
        reference: ObjectRef,
        range: ByteRange,
    ) -> Operation<'a, Box<dyn ByteStream>> {
        Box::pin(Self::open_range(self, grant, reference, range))
    }

    fn release<'a>(&'a self, grant: &'a OwnerGrant, request: ReleaseRequest) -> Operation<'a, ()> {
        Box::pin(Self::release(self, grant, request))
    }
}
