//! Bambu Lab's store: its invoice PDF, downloaded from the order's page, and its order emails.
//! Each line names the product, such as `PETG-CF`, and a variant with the color's code, such as
//! `Titan Gray (31101) / Refill / 1 kg`. The catalog knows Bambu Lab's colors by that code.

mod email;
mod pdf;

pub use email::from_email;
pub use pdf::from_pdf;

use super::Filament;
use super::money;
use super::variant;

/// The maker, as the catalog names it.
const BRAND: &str = "Bambu Lab";

/// The currency of a Bambu Lab store's file: the US store's is USD, and others by their symbol.
fn currency(lines: &[String]) -> Option<String> {
    let us_store = lines
        .iter()
        .any(|line| line == "Bambu Lab US" || line.contains("us.store.bambulab.com"));
    if us_store {
        return Some("USD".to_string());
    }
    lines
        .iter()
        .find_map(|line| money::currency_of_symbol(line))
        .map(str::to_string)
}

/// The filament a line's product and variant name, when it is filament.
fn filament(product: &str, variant: Option<&str>) -> Option<Filament> {
    variant::filament(BRAND, product, variant?)
}
