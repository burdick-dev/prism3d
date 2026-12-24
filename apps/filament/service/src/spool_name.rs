//! How a message names a spool, in one place: "K7Q2M (Bambu Lab PLA Basic Aqua Blue)", after the
//! word "spool". The Filament web app uses the same format in `apps/filament/web/src/data/spool-names.ts`.

use crate::details::Stored;

/// Spool `code` with its brand, filament and color from its own values, leaving out the parts it
/// doesn't know, and the parentheses too when it knows none. A spool whose filament is to be
/// chosen is named by what the seller called it.
pub fn spool_name(code: &str, stored: &Stored) -> String {
    let Some(entry) = stored.entry() else {
        return match stored.to_choose() {
            Some(name) => format!("{code} ({name})"),
            None => code.to_string(),
        };
    };
    let known: Vec<&str> = [
        entry.filament.brand.as_str(),
        entry.filament.name.as_str(),
        entry.color.name.as_str(),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect();
    if known.is_empty() {
        return code.to_string();
    }
    format!("{code} ({})", known.join(" "))
}
