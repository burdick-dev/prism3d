//! Spools on order (ADR 0026): bought but not yet arrived, so with nothing that needs the spool in
//! hand.

use super::NewSpools;
use super::Refusal;

impl NewSpools {
    /// Refuses a spool on order with a place, a position, a tag or filament already used.
    pub(super) fn check_on_order(&self) -> Result<(), Refusal> {
        let in_hand = [
            self.place.is_some(),
            self.position.is_some(),
            self.nfc_tag.is_some(),
            self.rfid_tag.is_some(),
            self.remaining_weight_grams.is_some(),
        ];
        if self.on_order && in_hand.contains(&true) {
            return Err(Refusal::OnOrder);
        }
        Ok(())
    }
}
