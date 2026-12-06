//! Catalog entries and physical spools.
//!
//! Printers, HTTP, and storage do not belong in this crate.

/// Name of this library, so the server can link it before the catalog exists.
pub const LIBRARY_NAME: &str = "filament";

#[cfg(test)]
mod tests {
    use super::LIBRARY_NAME;

    #[test]
    fn names_the_library() {
        assert_eq!(LIBRARY_NAME, "filament");
    }
}
