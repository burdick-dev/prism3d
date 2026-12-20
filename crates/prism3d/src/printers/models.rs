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
    pub brand: Option<&'static str>,
    pub description: &'static str,
    pub protocol: Protocol,
    /// Which drawing the card uses: `toolchanger`, `single`, `enclosed`, `open-frame`,
    /// or `open-toolchanger`.
    pub drawing: &'static str,
    /// Whether the printer has a door sensor, so the door it reports means something.
    #[serde(skip)]
    pub door_sensor: bool,
    /// The highest chamber temperature that can be set, for a printer that heats its chamber.
    #[serde(skip)]
    pub chamber_limit: Option<u16>,
}

impl Model {
    pub(super) fn is_snapmaker_u1(&self) -> bool {
        self.id == "snapmaker-u1"
    }
}

pub const OTHER: &str = "other-moonraker";

const PRUSA: &str = "Prusa";
const BAMBU_LAB: &str = "Bambu Lab";

pub const MODELS: &[Model] = &[
    Model {
        id: "snapmaker-u1",
        name: "Snapmaker U1",
        brand: Some("Snapmaker"),
        description: "Enclosed four-toolhead",
        protocol: Protocol::Moonraker,
        drawing: "toolchanger",
        door_sensor: false,
        chamber_limit: None,
    },
    Model {
        id: "prusa-core-one",
        name: "Prusa CORE One",
        brand: Some(PRUSA),
        description: "Enclosed CoreXY",
        protocol: Protocol::PrusaLink,
        drawing: "enclosed",
        door_sensor: false,
        chamber_limit: None,
    },
    Model {
        id: "prusa-core-one-l",
        name: "Prusa CORE One L",
        brand: Some(PRUSA),
        description: "Large enclosed CoreXY",
        protocol: Protocol::PrusaLink,
        drawing: "enclosed",
        door_sensor: false,
        chamber_limit: None,
    },
    Model {
        id: "prusa-mk4s",
        name: "Prusa MK4S",
        brand: Some(PRUSA),
        description: "Open frame",
        protocol: Protocol::PrusaLink,
        drawing: "open-frame",
        door_sensor: false,
        chamber_limit: None,
    },
    Model {
        id: "prusa-mk4",
        name: "Prusa MK4",
        brand: Some(PRUSA),
        description: "Open frame",
        protocol: Protocol::PrusaLink,
        drawing: "open-frame",
        door_sensor: false,
        chamber_limit: None,
    },
    Model {
        id: "prusa-mini-plus",
        name: "Prusa MINI+",
        brand: Some(PRUSA),
        description: "Compact open frame",
        protocol: Protocol::PrusaLink,
        drawing: "open-frame",
        door_sensor: false,
        chamber_limit: None,
    },
    Model {
        id: "prusa-xl",
        name: "Prusa XL",
        brand: Some(PRUSA),
        description: "Large-format toolchanger",
        protocol: Protocol::PrusaLink,
        drawing: "open-toolchanger",
        door_sensor: false,
        chamber_limit: None,
    },
    Model {
        id: "bambu-x1c",
        name: "Bambu Lab X1 Carbon",
        brand: Some(BAMBU_LAB),
        description: "Enclosed CoreXY",
        protocol: Protocol::Bambu,
        drawing: "enclosed",
        door_sensor: true,
        chamber_limit: None,
    },
    Model {
        id: "bambu-x1",
        name: "Bambu Lab X1",
        brand: Some(BAMBU_LAB),
        description: "Enclosed CoreXY",
        protocol: Protocol::Bambu,
        drawing: "enclosed",
        door_sensor: true,
        chamber_limit: None,
    },
    Model {
        id: "bambu-x1e",
        name: "Bambu Lab X1E",
        brand: Some(BAMBU_LAB),
        description: "Enclosed CoreXY",
        protocol: Protocol::Bambu,
        drawing: "enclosed",
        door_sensor: true,
        chamber_limit: Some(60),
    },
    Model {
        id: "bambu-p1s",
        name: "Bambu Lab P1S",
        brand: Some(BAMBU_LAB),
        description: "Enclosed CoreXY",
        protocol: Protocol::Bambu,
        drawing: "enclosed",
        door_sensor: false,
        chamber_limit: None,
    },
    Model {
        id: "bambu-p1p",
        name: "Bambu Lab P1P",
        brand: Some(BAMBU_LAB),
        description: "Open CoreXY",
        protocol: Protocol::Bambu,
        drawing: "open-frame",
        door_sensor: false,
        chamber_limit: None,
    },
    Model {
        id: "bambu-p2s",
        name: "Bambu Lab P2S",
        brand: Some(BAMBU_LAB),
        description: "Enclosed CoreXY",
        protocol: Protocol::Bambu,
        drawing: "enclosed",
        door_sensor: true,
        chamber_limit: None,
    },
    Model {
        id: "bambu-a1",
        name: "Bambu Lab A1",
        brand: Some(BAMBU_LAB),
        description: "Open frame",
        protocol: Protocol::Bambu,
        drawing: "open-frame",
        door_sensor: false,
        chamber_limit: None,
    },
    Model {
        id: "bambu-a1-mini",
        name: "Bambu Lab A1 mini",
        brand: Some(BAMBU_LAB),
        description: "Compact open frame",
        protocol: Protocol::Bambu,
        drawing: "open-frame",
        door_sensor: false,
        chamber_limit: None,
    },
    Model {
        id: "bambu-h2d",
        name: "Bambu Lab H2D",
        brand: Some(BAMBU_LAB),
        description: "Enclosed dual nozzle",
        protocol: Protocol::Bambu,
        drawing: "enclosed",
        door_sensor: true,
        chamber_limit: Some(65),
    },
    Model {
        id: "bambu-h2d-pro",
        name: "Bambu Lab H2D Pro",
        brand: Some(BAMBU_LAB),
        description: "Enclosed dual nozzle",
        protocol: Protocol::Bambu,
        drawing: "enclosed",
        door_sensor: true,
        chamber_limit: Some(65),
    },
    Model {
        id: "bambu-h2s",
        name: "Bambu Lab H2S",
        brand: Some(BAMBU_LAB),
        description: "Large enclosed CoreXY",
        protocol: Protocol::Bambu,
        drawing: "enclosed",
        door_sensor: true,
        chamber_limit: Some(65),
    },
    Model {
        id: "bambu-h2c",
        name: "Bambu Lab H2C",
        brand: Some(BAMBU_LAB),
        description: "Enclosed toolchanger",
        protocol: Protocol::Bambu,
        drawing: "toolchanger",
        door_sensor: true,
        chamber_limit: Some(65),
    },
    Model {
        id: "bambu-h3c",
        name: "Bambu Lab H3C",
        brand: Some(BAMBU_LAB),
        description: "Enclosed toolchanger",
        protocol: Protocol::Bambu,
        drawing: "toolchanger",
        door_sensor: true,
        chamber_limit: Some(65),
    },
    Model {
        id: OTHER,
        name: "Other Moonraker printer",
        brand: None,
        description: "Moonraker printer",
        protocol: Protocol::Moonraker,
        drawing: "single",
        door_sensor: false,
        chamber_limit: None,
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
        assert_eq!(
            find("prusa-core-one").map(|model| model.protocol),
            Some(Protocol::PrusaLink)
        );
    }
}
