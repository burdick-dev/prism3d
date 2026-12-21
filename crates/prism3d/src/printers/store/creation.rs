//! A workshop connection starts from local inputs, never a personal snapshot.

use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

use super::Connection;
use crate::error::{ApiError, ApiResult, internal};
use crate::printers::protocol::{BambuControls, DeveloperMode, Target};
use crate::printers::{Model, Protocol};

pub(crate) struct NewPrinter<'a> {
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
        let revision = sqlx::query_scalar(
            "insert into printers (id, name, protocol, address, access_token, status, model,
                                   access_user, serial, location, developer_mode, bambu_manual, prusa_hardware,
                                   camera_rotation)
             values ($1, $2, $6, $3, $4, 'connected', $5, $7, $8, $9, coalesce($10, 'unverified'), $11, $12, $13)
             returning connection_revision",
        )
        .bind(id)
        .bind(self.name.trim())
        .bind(self.target.address)
        .bind(self.target.secret)
        .bind(self.model.id)
        .bind(self.model.protocol.as_str())
        .bind(self.target.username)
        .bind(self.target.serial)
        .bind(self.location)
        .bind(access.map(|(mode, _)| mode.as_str()))
        .bind(access.is_some_and(|(_, controls)| controls == BambuControls::Manual))
        .bind(hardware)
        .bind(self.camera_rotation)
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

/// Serialize the absence check through insertion, even for different profiles,
/// addresses and server processes. Never hold this lock across a printer probe.
pub(in crate::printers) async fn prusalink_match(
    db: &mut PgConnection,
    address: &str,
    hardware: Option<[u8; 32]>,
    except: Option<Uuid>,
) -> ApiResult<Option<Uuid>> {
    sqlx::query("select pg_advisory_xact_lock(hashtext('prism3d:prusalink:setup'))")
        .execute(&mut *db)
        .await
        .map_err(internal("lock PrusaLink setup"))?;
    if let Some(hardware) = hardware {
        let ids: Vec<Uuid> = sqlx::query_scalar(
            "select id from printers where protocol = 'prusalink' and address is not null
             and prusa_hardware = $1 order by id limit 2 for share",
        )
        .bind(hardware)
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
    let saved: Vec<String> = sqlx::query_scalar(
        "select address from printers where protocol = 'prusalink'
         and address is not null and id is distinct from $1",
    )
    .bind(except)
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
