use serde::Serialize;

use super::Protocol;

/// A printer model someone can pick when adding a printer.
///
/// The model chooses the drawing and the description on the card. It does not
/// decide how many toolheads the card shows; those are read from the printer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub protocol: Protocol,
    /// Which drawing the card uses: `toolchanger` or `single`.
    pub drawing: &'static str,
}

pub const OTHER: &str = "other-moonraker";

pub const MODELS: &[Model] = &[
    Model {
        id: "snapmaker-u1",
        name: "Snapmaker U1",
        description: "Enclosed four-toolhead",
        protocol: Protocol::Moonraker,
        drawing: "toolchanger",
    },
    Model {
        id: OTHER,
        name: "Other Moonraker printer",
        description: "Moonraker printer",
        protocol: Protocol::Moonraker,
        drawing: "single",
    },
];

pub fn find(id: &str) -> Option<&'static Model> {
    MODELS.iter().find(|model| model.id == id)
}

/// A stored id that is missing or no longer in the list is shown as the generic model.
pub fn resolve(id: Option<&str>) -> &'static Model {
    id.and_then(find)
        .unwrap_or_else(|| find(OTHER).expect("generic model"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_or_missing_model_is_the_generic_one() {
        assert_eq!(resolve(Some("snapmaker-u1")).drawing, "toolchanger");
        assert_eq!(resolve(Some("retired-model")).id, OTHER);
        assert_eq!(resolve(None).id, OTHER);
        assert!(find("retired-model").is_none());
    }
}
