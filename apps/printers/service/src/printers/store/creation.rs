//! A workshop connection starts from local inputs, never a personal snapshot.

use sea_query::{Expr, ExprTrait, Func, LockType, Order, Query};
use uuid::Uuid;

use super::{Connection, PRINTERS};
use crate::database::{Engine, Read, Transaction, expressions::lock, query_read, query_tx};
use crate::error::{ApiError, ApiResult, internal};
use crate::postgres::is_distinct_from;
use crate::printers::protocol::{BambuControls, DeveloperMode, Target};
use crate::printers::{Model, Protocol};

pub struct NewPrinter<'a> {
    pub(in crate::printers) name: &'a str,
    pub(in crate::printers) location: Option<&'a str>,
    pub(in crate::printers) camera_rotation: Option<i16>,
    pub(in crate::printers) target: Target<'a>,
    pub(in crate::printers) model: &'static Model,
}

impl NewPrinter<'_> {
    pub(in crate::printers) async fn insert(
        &self,
        db: Read<'_, '_>,
        access: Option<(DeveloperMode, BambuControls)>,
        hardware: Option<[u8; 32]>,
    ) -> sqlx::Result<Connection> {
        let id = Uuid::new_v4();
        let insert = Query::insert()
            .into_table(PRINTERS)
            .columns([
                "id",
                "name",
                "protocol",
                "address",
                "access_token",
                "status",
                "model",
                "access_user",
                "serial",
                "location",
                "developer_mode",
                "bambu_manual",
                "prusa_hardware",
                "camera_rotation",
            ])
            .values([
                Expr::val(id),
                Expr::val(self.name.trim()),
                Expr::val(self.model.protocol.as_str()),
                Expr::val(self.target.address),
                Expr::val(self.target.secret),
                Expr::val("connected"),
                Expr::val(self.model.id),
                Expr::val(self.target.username),
                Expr::val(self.target.serial),
                Expr::val(self.location),
                Func::coalesce([
                    Expr::val(access.map(|(mode, _)| mode.as_str())),
                    Expr::val("unverified"),
                ])
                .into(),
                Expr::val(access.is_some_and(|(_, controls)| controls == BambuControls::Manual)),
                Expr::val(hardware.map(Vec::from)),
                Expr::val(self.camera_rotation),
            ])
            .expect("each printer column has a value")
            .returning_col("connection_revision")
            .take();
        let revision = query_read!(db, insert, query_scalar_with, fetch_one)?;
        Ok(Connection {
            id,
            revision,
            bambu_observation_version: 0,
            protocol: self.model.protocol,
            address: self.target.address.to_owned(),
            username: self.target.username.map(str::to_owned),
            token: self.target.secret.map(str::to_owned),
            serial: self.target.serial.map(str::to_owned),
            model: self.model,
        })
    }
}

/// Serialize the absence check through insertion across profiles and server
/// processes. PostgreSQL's transaction-scoped advisory lock covers absent rows.
async fn lock_prusalink_setup(db: &mut Transaction<'_>) -> sqlx::Result<()> {
    if db.engine() == Engine::Sqlite {
        return Ok(());
    }
    let key = Func::cust("hashtext").arg("prism3d:prusalink:setup");
    let setup = Query::select()
        .expr(Func::cust("pg_advisory_xact_lock").arg(key))
        .take();
    query_tx!(db, setup, query_with, execute).map(drop)
}

/// Never hold the setup lock across a printer probe.
pub(in crate::printers) async fn prusalink_match(
    db: &mut Transaction<'_>,
    address: &str,
    hardware: Option<[u8; 32]>,
    except: Option<Uuid>,
) -> ApiResult<Option<Uuid>> {
    lock_prusalink_setup(db)
        .await
        .map_err(internal("lock PrusaLink setup"))?;
    if let Some(hardware) = hardware {
        let mut verified = Query::select()
            .column("id")
            .from(PRINTERS)
            .and_where(Expr::col("protocol").eq("prusalink"))
            .and_where(Expr::col("address").is_not_null())
            .and_where(Expr::col("prusa_hardware").eq(Vec::from(hardware)))
            .order_by("id", Order::Asc)
            .limit(2)
            .take();
        lock(&mut verified, db.engine(), LockType::Share);
        let ids: Vec<Uuid> = query_tx!(&mut *db, verified, query_scalar_with, fetch_all)
            .map_err(internal("find verified PrusaLink connection"))?;
        match ids.as_slice() {
            [] => {}
            [id] => return Ok(Some(*id)),
            _ => {
                return Err(ApiError::CodedConflict {
                    code: "prusalink_ambiguous",
                    reason: "More than one workshop printer reports this hardware. Resolve the duplicate first.",
                });
            }
        }
    }
    // Compare legacy spellings with the same normalization used for new
    // addresses. An address collision is never proof of hardware identity.
    let addresses = Query::select()
        .column("address")
        .from(PRINTERS)
        .and_where(Expr::col("protocol").eq("prusalink"))
        .and_where(Expr::col("address").is_not_null())
        .and_where(is_distinct_from(Expr::col("id"), except))
        .take();
    let saved: Vec<String> = query_tx!(db, addresses, query_scalar_with, fetch_all)
        .map_err(internal("check PrusaLink address"))?;
    if saved
        .iter()
        .any(|other| Protocol::PrusaLink.normalize_address(other).as_deref() == Ok(address))
    {
        return Err(ApiError::CodedConflict {
            code: "prusalink_address_in_use",
            reason: "A workshop printer already uses this PrusaLink address. Check its connection.",
        });
    }
    Ok(None)
}
