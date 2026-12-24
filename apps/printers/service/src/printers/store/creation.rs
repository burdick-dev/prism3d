//! A workshop connection starts from local inputs, never a personal snapshot.

use sea_query::{Expr, ExprTrait, Func, LockType, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgConnection, PgExecutor};
use uuid::Uuid;

use super::{Connection, PRINTERS};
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
        db: impl PgExecutor<'_>,
        access: Option<(DeveloperMode, BambuControls)>,
        hardware: Option<[u8; 32]>,
    ) -> sqlx::Result<Connection> {
        let id = Uuid::new_v4();
        let (sql, args) = Query::insert()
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
            .build_sqlx(PostgresQueryBuilder);
        let revision = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
            .fetch_one(db)
            .await?;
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
async fn lock_prusalink_setup(db: &mut PgConnection) -> sqlx::Result<()> {
    let key = Func::cust("hashtext").arg("prism3d:prusalink:setup");
    let (sql, args) = Query::select()
        .expr(Func::cust("pg_advisory_xact_lock").arg(key))
        .build_sqlx(PostgresQueryBuilder);
    sqlx::query_with(AssertSqlSafe(sql), args)
        .execute(db)
        .await
        .map(drop)
}

/// Never hold the setup lock across a printer probe.
pub(in crate::printers) async fn prusalink_match(
    db: &mut PgConnection,
    address: &str,
    hardware: Option<[u8; 32]>,
    except: Option<Uuid>,
) -> ApiResult<Option<Uuid>> {
    lock_prusalink_setup(db)
        .await
        .map_err(internal("lock PrusaLink setup"))?;
    if let Some(hardware) = hardware {
        let (sql, args) = Query::select()
            .column("id")
            .from(PRINTERS)
            .and_where(Expr::col("protocol").eq("prusalink"))
            .and_where(Expr::col("address").is_not_null())
            .and_where(Expr::col("prusa_hardware").eq(Vec::from(hardware)))
            .order_by("id", Order::Asc)
            .limit(2)
            .lock(LockType::Share)
            .build_sqlx(PostgresQueryBuilder);
        let ids: Vec<Uuid> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
            .fetch_all(&mut *db)
            .await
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
    let (sql, args) = Query::select()
        .column("address")
        .from(PRINTERS)
        .and_where(Expr::col("protocol").eq("prusalink"))
        .and_where(Expr::col("address").is_not_null())
        .and_where(is_distinct_from(Expr::col("id"), except))
        .build_sqlx(PostgresQueryBuilder);
    let saved: Vec<String> = sqlx::query_scalar_with(AssertSqlSafe(sql), args)
        .fetch_all(db)
        .await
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
