//! Contracts provided by the owner of machine connections and observed jobs.

use crate::ids::uuid_id;

mod fdm_v1;
mod replay_v1;

pub mod materials_v1;
pub mod usage_v1;

uuid_id!(
    /// Stable Machines record for a physical machine; not an address or display name.
    MachineId
);
uuid_id!(
    /// Stable Machines job record, not a Production job or printer-supplied ID.
    JobId
);
