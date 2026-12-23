//! How to reach each saved printer.

use sqlx::PgPool;
use uuid::Uuid;

use crate::printers::models;
use crate::printers::protocol::Protocol;
use crate::printers::protocol::Target;

/// How to reach one printer. A row whose protocol this build does not know is skipped.
#[derive(Clone)]
pub struct Connection {
    pub id: Uuid,
    pub revision: Uuid,
    pub(in crate::printers) bambu_observation_version: i64,
    pub protocol: Protocol,
    pub address: String,
    pub username: Option<String>,
    pub token: Option<String>,
    pub serial: Option<String>,
    pub model: &'static models::Model,
}

impl Connection {
    pub fn target(&self) -> Target<'_> {
        Target {
            address: &self.address,
            username: self.username.as_deref(),
            secret: self.token.as_deref(),
            serial: self.serial.as_deref(),
        }
    }

    /// Only model changes that affect a running session's interpretation need a new session.
    pub fn polling_changed(&self, previous: &Self) -> bool {
        self.model.door_sensor != previous.model.door_sensor
            || self.model.is_snapmaker_u1() != previous.model.is_snapmaker_u1()
    }
}

type ConnectionRow = (
    Uuid,
    Uuid,
    i64,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn to_connection(
    (id, revision, bambu_observation_version, protocol, address, username, token, serial, model): ConnectionRow,
) -> Option<Connection> {
    let Some(protocol) = Protocol::parse(&protocol) else {
        tracing::warn!(printer = %id, %protocol, "printer uses a protocol this build does not know");
        return None;
    };
    let token = token.filter(|token| !token.trim().is_empty());
    Some(Connection {
        id,
        revision,
        bambu_observation_version,
        protocol,
        address,
        username,
        token,
        serial,
        model: models::resolve(model.as_deref()),
    })
}

pub async fn connection(pool: &PgPool, id: Uuid) -> Result<Option<Connection>, sqlx::Error> {
    let row: Option<ConnectionRow> = sqlx::query_as(
        "select id, connection_revision, bambu_observation_version, protocol, address, access_user, access_token, serial, model from printers
         where id = $1 and address is not null",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.and_then(to_connection))
}

pub async fn connections(pool: &PgPool) -> Result<Vec<Connection>, sqlx::Error> {
    let rows: Vec<ConnectionRow> = sqlx::query_as(
        "select id, connection_revision, bambu_observation_version, protocol, address, access_user, access_token, serial, model from printers where address is not null",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().filter_map(to_connection).collect())
}

/// The saved consent only applies to this exact session revision.
pub(in crate::printers) async fn manual_for(
    db: impl sqlx::PgExecutor<'_>,
    printer: &Connection,
) -> sqlx::Result<Option<bool>> {
    sqlx::query_scalar(
        "select bambu_manual from printers where id = $1 and connection_revision = $2
         and address = $3 and access_token is not distinct from $4 and serial is not distinct from $5",
    )
    .bind(printer.id)
    .bind(printer.revision)
    .bind(&printer.address)
    .bind(&printer.token)
    .bind(&printer.serial)
    .fetch_optional(db)
    .await
}

pub(in crate::printers) async fn session_is_current(pool: &PgPool, printer: &Connection) -> bool {
    sqlx::query_scalar(
        "select exists (select from printers where id = $1 and connection_revision = $2
                        and address is not null)",
    )
    .bind(printer.id)
    .bind(printer.revision)
    .fetch_one(pool)
    .await
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(protocol: &str, token: Option<&str>, model: Option<&str>) -> ConnectionRow {
        (
            Uuid::nil(),
            Uuid::nil(),
            0,
            protocol.to_string(),
            "192.168.1.5".to_string(),
            None,
            token.map(str::to_string),
            None,
            model.map(str::to_string),
        )
    }

    #[test]
    fn a_printer_with_a_protocol_this_build_does_not_know_is_skipped() {
        assert!(to_connection(row("octoprint", None, None)).is_none());
        assert!(to_connection(row("moonraker", None, None)).is_some());
    }

    #[test]
    fn a_blank_saved_key_is_no_key() {
        let key = |token| to_connection(row("moonraker", token, None)).unwrap().token;
        assert_eq!(key(Some("  ")), None);
        assert_eq!(key(None), None);
        assert_eq!(key(Some("secret")).as_deref(), Some("secret"));
    }

    #[test]
    fn the_door_sensor_follows_the_saved_model() {
        let sensor = |model| {
            to_connection(row("bambu", None, model))
                .unwrap()
                .model
                .door_sensor
        };
        assert!(!sensor(None));
        assert!(!sensor(Some("no-such-model")));
        assert!(sensor(Some("bambu-x1c")));
    }

    #[test]
    fn a_target_borrows_the_connections_fields() {
        let connection = to_connection(row("bambu", Some("code"), None)).unwrap();
        let target = connection.target();
        assert_eq!(
            (target.address, target.secret),
            ("192.168.1.5", Some("code"))
        );
    }
}
