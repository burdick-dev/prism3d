use prism3d_contracts::snapshots_v1::Module;
use prism3d_snapshots::{Config, Database, Participant, Schema};

use super::{INVENTORY, SQLITE};
use crate::database::Pool;

impl Pool {
    /// Export Filament's own database, including replay positions and pending
    /// notices. The separately versioned catalog is not part of this database.
    #[must_use]
    pub fn snapshot(&self, config: Config) -> Participant {
        let db = match self {
            Self::Postgres(db) => Database::postgres(db, &INVENTORY),
            Self::Sqlite(db) => Database::sqlite(db, &SQLITE),
        };
        db.participant(
            config,
            Schema {
                module: Module::Filament,
                tables: TABLES,
                sequences: &[
                    "spools_number_seq",
                    "spool_events_position_seq",
                    "filament_placement_visits_id_seq",
                    "dryer_samples_seq_seq",
                    "spoolman_filaments_number_seq",
                    "spoolman_vendors_number_seq",
                ],
                inventory: None,
            },
        )
    }
}

const TABLES: &[&str] = &[
    "_sqlx_migrations",
    "retired_spool_codes",
    "retired_place_codes",
    "reusable_spool_types",
    "places",
    "spools",
    "spool_tags",
    "spool_events",
    "spool_imports",
    "filament_machine_display",
    "filament_slot_display",
    "filament_job_display",
    "filament_machines_checkpoints",
    "filament_occupancy_evidence",
    "filament_placement_visits",
    "printer_reports_applied",
    "spool_prints",
    "filament_usage_reconcile",
    "filament_inventory_history",
    "filament_ledger_receipts",
    "place_climate_bindings",
    "place_sensor_observations",
    "dryer_settings",
    "dryer_visits",
    "dryer_samples",
    "dryer_sessions",
    "assisted_visits",
    "assisted_temperatures",
    "drying_entries",
    "drying_entry_spools",
    "api_clients",
    "api_tokens",
    "client_prints",
    "client_usage_reports",
    "tailscale_connection",
    "tailnet_devices",
    "spoolman_addresses",
    "trusted_proxies",
    "spoolman_filaments",
    "spoolman_vendors",
    "filament_notices",
];
