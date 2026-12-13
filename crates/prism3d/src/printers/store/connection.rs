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
    pub protocol: Protocol,
    pub address: String,
    pub username: Option<String>,
    pub token: Option<String>,
    pub serial: Option<String>,
    /// Whether the model's door sensor means something, so an open door is raised as an error.
    pub door_sensor: bool,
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
}

type ConnectionRow = (
    Uuid,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn to_connection(
    (id, protocol, address, username, token, serial, model): ConnectionRow,
) -> Option<Connection> {
    let Some(protocol) = Protocol::parse(&protocol) else {
        tracing::warn!(printer = %id, %protocol, "printer uses a protocol this build does not know");
        return None;
    };
    let token = token.filter(|token| !token.trim().is_empty());
    Some(Connection {
        id,
        protocol,
        address,
        username,
        token,
        serial,
        door_sensor: models::resolve(model.as_deref()).door_sensor,
    })
}

pub async fn connection(pool: &PgPool, id: Uuid) -> Result<Option<Connection>, sqlx::Error> {
    let row: Option<ConnectionRow> = sqlx::query_as(
        "select id, protocol, address, access_user, access_token, serial, model from printers
         where id = $1 and address is not null",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row.and_then(to_connection))
}

pub async fn connections(pool: &PgPool) -> Result<Vec<Connection>, sqlx::Error> {
    let rows: Vec<ConnectionRow> = sqlx::query_as(
        "select id, protocol, address, access_user, access_token, serial, model from printers where address is not null",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().filter_map(to_connection).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(protocol: &str, token: Option<&str>, model: Option<&str>) -> ConnectionRow {
        (
            Uuid::nil(),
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
