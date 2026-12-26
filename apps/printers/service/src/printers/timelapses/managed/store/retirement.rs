use prism3d_contracts::storage::objects_v1::{Content, ObjectRef, StorageError, WriteRequest};

use super::{Expr, ExprTrait, HISTORY, MEDIA, Order, Pool, Query, Uuid, VERSION, query_pool};

// Page by immutable key. A damaged or unreachable operation cannot prevent
// later retirements from being attempted on the next pass.
const PAGE_SIZE: u64 = 32;

#[derive(sqlx::FromRow)]
pub(in crate::printers::timelapses::managed) struct Pending {
    pub write_id: Uuid,
    pub object_id: Option<Uuid>,
    location_id: Uuid,
    bytes: i32,
    sha256: Vec<u8>,
}

impl Pending {
    pub fn request(&self) -> Result<WriteRequest, StorageError> {
        Ok(WriteRequest {
            id: self.write_id.into(),
            location: self.location_id.into(),
            content: Content {
                bytes: u64::try_from(self.bytes).map_err(|_negative| StorageError::Uncertain)?,
                sha256: self
                    .sha256
                    .as_slice()
                    .try_into()
                    .map_err(|_length| StorageError::Uncertain)?,
            },
        })
    }

    fn exact(&self, lineage: Uuid) -> Expr {
        pending(lineage)
            .and(Expr::col("write_id").eq(self.write_id))
            .and(Expr::col("location_id").eq(self.location_id))
            .and(Expr::col("bytes").eq(self.bytes))
            .and(Expr::col("sha256").eq(self.sha256.clone()))
    }

    // Cancellation can win after Storage published but before Machines
    // linked the receipt. Persist the exact recovered target before release.
    pub async fn confirm(
        &mut self,
        pool: &Pool,
        lineage: Uuid,
        reference: ObjectRef,
    ) -> sqlx::Result<()> {
        let object = Uuid::from(reference.object);
        let expected = match self.object_id {
            Some(_) => Expr::col("object_id").eq(object),
            None => Expr::col("object_id").is_null(),
        };
        let update = Query::update()
            .table(MEDIA)
            .value("object_id", object)
            .and_where(self.exact(lineage))
            .and_where(expected)
            .and_where(unlinked(Expr::val(object)))
            .take();
        if query_pool!(pool, update, query_with, execute)?.rows_affected() != 1 {
            return Err(sqlx::Error::RowNotFound);
        }
        self.object_id = Some(object);
        Ok(())
    }

    pub async fn acknowledge(&self, pool: &Pool, lineage: Uuid) -> sqlx::Result<()> {
        let receipt = match self.object_id {
            Some(id) => Expr::col("object_id").eq(id),
            None => Expr::col("object_id").is_null(),
        };
        let update = Query::update()
            .table(MEDIA)
            .value("retirement", 2_i16)
            .and_where(self.exact(lineage))
            .and_where(receipt)
            .take();
        if query_pool!(pool, update, query_with, execute)?.rows_affected() != 1 {
            return Err(sqlx::Error::RowNotFound);
        }
        Ok(())
    }
}

fn unlinked(object: Expr) -> Expr {
    Expr::exists(
        Query::select()
            .column("id")
            .from("timelapses")
            .and_where(Expr::col("media_id").eq(object))
            .take(),
    )
    .not()
}

fn pending(lineage: Uuid) -> Expr {
    let history = Query::select()
        .column("singleton")
        .from(HISTORY)
        .and_where(Expr::col("lineage").eq(lineage))
        .and_where(Expr::col("contract_version").eq(i32::from(VERSION)))
        .take();
    Expr::col("retirement")
        .eq(1_i16)
        .and(Expr::exists(history))
        .and(unlinked(Expr::col((MEDIA, "object_id"))))
}

pub(in crate::printers::timelapses::managed) async fn page(
    pool: &Pool,
    lineage: Uuid,
    after: Option<Uuid>,
) -> sqlx::Result<Vec<Pending>> {
    let mut query = Query::select();
    query
        .columns(["write_id", "object_id", "location_id", "bytes", "sha256"])
        .from(MEDIA)
        .and_where(pending(lineage))
        .order_by("write_id", Order::Asc)
        .limit(PAGE_SIZE);
    if let Some(id) = after {
        query.and_where(Expr::col("write_id").gt(id));
    }
    query_pool!(pool, query, query_as_with, fetch_all)
}
