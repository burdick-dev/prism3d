//! How a material is named. The catalog and Bambu Lab's printers name a support filament by the
//! material it supports and "-S": "PLA-S" is Support for PLA, a material of its own.

/// Whether `material` is a support's code, such as "PLA-S", and not the material it supports.
#[must_use]
pub fn is_support(material: &str) -> bool {
    support_of(material).is_some()
}

/// A material as a person reads it: "PLA-S" is "PLA Support"; any other as it is.
#[must_use]
pub fn material_name(material: &str) -> String {
    support_of(material).map_or_else(|| material.to_string(), |base| format!("{base} Support"))
}

/// The material a support's code supports: "PLA" for "PLA-S".
fn support_of(material: &str) -> Option<&str> {
    material
        .trim()
        .strip_suffix("-S")
        .filter(|base| !base.is_empty())
}

#[cfg(test)]
mod tests {
    use super::is_support;
    use super::material_name;

    #[test]
    fn a_support_code_reads_as_the_material_it_supports() {
        assert_eq!(material_name("PLA-S"), "PLA Support");
        assert_eq!(material_name("PA12-S"), "PA12 Support");
        assert_eq!(material_name("PLA"), "PLA");
        assert_eq!(material_name("PLA-CF"), "PLA-CF");
        assert_eq!(material_name("-S"), "-S");
    }

    #[test]
    fn only_a_support_code_is_a_support() {
        assert!(is_support("PLA-S"));
        assert!(is_support(" PA-S "));
        assert!(!is_support("PLA"));
        assert!(!is_support("PLA-CF"));
        assert!(!is_support("-S"));
    }
}
