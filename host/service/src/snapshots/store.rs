//! Each step commits separately. No Host database transaction spans a peer
//! operation. A stale task cannot overwrite a release fence or a later step.
use prism3d_contracts::snapshots_v1::{SnapshotError, SnapshotKey};
use prism3d_host_db::{Pool, query_pool};
use sea_query::{Expr, ExprTrait, Query};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::record::Record;

const TABLE: &str = "installation_snapshots";

fn uncertain(error: sqlx::Error) -> SnapshotError {
    tracing::warn!(%error, "cannot verify Host snapshot journal");
    SnapshotError::Uncertain
}

fn invalid(error: serde_json::Error) -> SnapshotError {
    tracing::warn!(
        line = error.line(),
        column = error.column(),
        "invalid Host snapshot record"
    );
    SnapshotError::Uncertain
}

fn encode(record: &Record) -> Result<(String, Vec<u8>), SnapshotError> {
    let text = serde_json::to_string(record).map_err(invalid)?;
    let digest = Sha256::digest(text.as_bytes()).to_vec();
    Ok((text, digest))
}

pub(super) struct Entry {
    pub record: Record,
    digest: Vec<u8>,
}

impl Entry {
    pub async fn load(pool: &Pool, key: SnapshotKey) -> Result<Option<Self>, SnapshotError> {
        let statement = Query::select()
            .columns(["record", "digest"])
            .from(TABLE)
            .and_where(Expr::col("id").eq(Uuid::from(key.id)))
            .take();
        let row: Option<(String, Vec<u8>)> =
            query_pool!(pool, statement, query_as_with, fetch_optional).map_err(uncertain)?;
        let Some((text, digest)) = row else {
            return Ok(None);
        };
        if Sha256::digest(text.as_bytes()).as_slice() != digest {
            return Err(SnapshotError::Unverified);
        }
        Ok(Some(Self {
            record: serde_json::from_str(&text).map_err(invalid)?,
            digest,
        }))
    }

    pub async fn accept(pool: &Pool, record: Record) -> Result<Self, SnapshotError> {
        let (text, digest) = encode(&record)?;
        let statement = Query::insert()
            .into_table(TABLE)
            .columns(["id", "record", "digest"])
            .values_panic([
                Expr::val(Uuid::from(record.header().key.id)),
                Expr::val(text),
                Expr::val(digest.clone()),
            ])
            .take();
        query_pool!(pool, statement, query_with, execute).map_err(uncertain)?;
        Ok(Self { record, digest })
    }

    pub async fn save(&mut self, pool: &Pool) -> Result<(), SnapshotError> {
        let (text, digest) = encode(&self.record)?;
        let statement = Query::update()
            .table(TABLE)
            .value("record", text)
            .value("digest", digest.clone())
            .and_where(Expr::col("id").eq(Uuid::from(self.record.header().key.id)))
            .and_where(Expr::col("digest").eq(self.digest.clone()))
            .take();
        if query_pool!(pool, statement, query_with, execute)
            .map_err(uncertain)?
            .rows_affected()
            != 1
        {
            return Err(SnapshotError::Uncertain);
        }
        self.digest = digest;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
