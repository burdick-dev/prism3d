//! A narrow compatibility check, never a safety verdict or a start permit.
//! Compare one explicit Orca tool with reviewed requirements and live hardware.
mod toolpath;

use std::num::NonZeroU32;

use bytes::Bytes;
use toolpath::Toolpath;
pub use toolpath::{Envelope, Span};

use super::transfer::{Error, MAX_GCODE};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Blocker {
    #[error("export the plate with an explicit supported U1 build surface")]
    Surface,
    #[error(
        "install the build surface specified by the export or re-slice for the installed plate"
    )]
    SurfaceMismatch,
    #[error("export a single Snapmaker U1 plate with one complete Orca configuration block")]
    Profile,
    #[error("export a single-tool plate with an explicit T0–T3 selection and no remapping")]
    Tool,
    #[error("export a uniform U1 nozzle size and a known material for the selected tool")]
    Settings,
    #[error("the selected nozzle or filament differs from the slice; review the exact export")]
    Review,
    #[error("check the U1 connection and firmware report")]
    Machine,
    #[error("check the live tool mapping; only a direct mapping is supported")]
    Mapping,
    #[error("check the installed nozzle or re-slice for its reported diameter")]
    Nozzle,
    #[error("load the matching filament and verify the selected feed on the printer")]
    Filament,
    #[error("export linear millimetre moves with explicit coordinates and no custom transforms")]
    Motion,
    #[error("check that the U1 reports complete travel and heater limits")]
    Limits,
    #[error("move or resize the plate and re-slice within the U1 printable volume")]
    Volume,
    #[error("export explicit, supported nozzle and bed temperatures for the selected tool")]
    Heating,
    #[error("re-slice with nozzle targets within the heater and extrusion limits")]
    Hotend,
    #[error("re-slice with bed targets within the heated bed limits")]
    Bed,
}

/// Orca serializes the U1's Smooth PEI option as "High Temp Plate".
#[derive(Clone, Copy, Debug, PartialEq, Eq, sqlx::Type)]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum Surface {
    TexturedPei,
    SmoothPei,
    GraphicEffect,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Slice {
    pub surface: Surface,
    /// Zero-based G-code tool, not the workshop's one-based display label.
    pub tool: usize,
    pub nozzle_microns: NonZeroU32,
    pub material: String,
    pub envelope: Envelope,
}

/// Reviewed workflow facts, independent of the request or storage schema.
pub struct Reviewed {
    pub nozzle_microns: Option<NonZeroU32>,
    pub materials: Vec<String>,
}

impl Reviewed {
    pub async fn inspect(&self, bytes: Bytes) -> Result<Slice, Error> {
        let slice = tokio::task::spawn_blocking(move || Slice::inspect(&bytes))
            .await
            .or(Err(Error::Unavailable))??;
        if self.nozzle_microns != Some(slice.nozzle_microns)
            || !matches!(self.materials.as_slice(), [one] if one.eq_ignore_ascii_case(&slice.material))
        {
            return Err(Blocker::Review.into());
        }
        Ok(slice)
    }
}

impl Slice {
    /// Slicer claims for review. The transfer re-inspects the digest-checked
    /// original instead of trusting a prior review or the filename.
    pub fn inspect(bytes: &[u8]) -> Result<Self, Blocker> {
        if bytes.len() > MAX_GCODE {
            return Err(Blocker::Profile);
        }
        let text = std::str::from_utf8(bytes).map_err(|_not_utf8| Blocker::Profile)?;
        let mut config = Config::default();
        let mut path = Toolpath::default();
        for line in text.lines() {
            if line.len() > 64 * 1024 || line.bytes().any(|b| b.is_ascii_control() && b != b'\t') {
                return Err(Blocker::Profile);
            }
            let line = line.trim_ascii();
            match line.strip_prefix(';') {
                Some(comment) => config.comment(comment.trim_ascii())?,
                None if line.is_empty() => {}
                None if config.open => return Err(Blocker::Profile),
                None => path.command(line.split_once(';').map_or(line, |(code, _)| code))?,
            }
        }
        let (tool, envelope) = path.finish()?;
        config.finish(tool, envelope)
    }
}

#[derive(Default)]
struct Config<'a> {
    open: bool,
    complete: bool,
    surface: Option<&'a str>,
    model: Option<&'a str>,
    nozzles: Option<&'a str>,
    materials: Option<&'a str>,
}

impl<'a> Config<'a> {
    fn comment(&mut self, line: &'a str) -> Result<(), Blocker> {
        match line {
            "CONFIG_BLOCK_START" if !self.open && !self.complete => self.open = true,
            "CONFIG_BLOCK_END" if self.open => {
                self.open = false;
                self.complete = true;
            }
            "CONFIG_BLOCK_START" | "CONFIG_BLOCK_END" => return Err(Blocker::Profile),
            _ => {
                let Some((key, value)) = line.split_once('=') else {
                    return Ok(());
                };
                let slot = match key.trim_ascii() {
                    "curr_bed_type" => &mut self.surface,
                    "printer_model" => &mut self.model,
                    "nozzle_diameter" => &mut self.nozzles,
                    "filament_type" => &mut self.materials,
                    _ => return Ok(()),
                };
                if !self.open || slot.replace(value.trim_ascii()).is_some() {
                    return Err(Blocker::Profile);
                }
            }
        }
        Ok(())
    }

    fn uniform_nozzle(&self) -> Result<NonZeroU32, Blocker> {
        // The U1 firmware compares the first declared diameter to each
        // used head. Do not guess the intent of a mixed-diameter export.
        let sizes = self.nozzles.ok_or(Blocker::Settings)?;
        let mut diameters = sizes.split(',').map(str::trim_ascii);
        let first = diameters.next().ok_or(Blocker::Settings)?;
        let microns = match first {
            "0.2" => 200,
            "0.4" => 400,
            "0.6" => 600,
            "0.8" => 800,
            _ => return Err(Blocker::Settings),
        };
        if !matches!(diameters.clone().count(), 0 | 3) || diameters.any(|size| size != first) {
            return Err(Blocker::Settings);
        }
        NonZeroU32::new(microns).ok_or(Blocker::Settings)
    }

    fn finish(self, tool: usize, envelope: Envelope) -> Result<Slice, Blocker> {
        if !self.complete || self.model != Some("Snapmaker U1") {
            return Err(Blocker::Profile);
        }
        let materials = self.materials.ok_or(Blocker::Settings)?;
        if materials.contains(['"', '\\']) || materials.split(';').count() > 4 {
            return Err(Blocker::Settings);
        }
        let material = materials
            .split(';')
            .nth(tool)
            .ok_or(Blocker::Settings)?
            .trim_ascii();
        if !matches!(material, "PLA" | "PETG" | "ABS" | "ASA" | "TPU") {
            return Err(Blocker::Settings);
        }
        Ok(Slice {
            surface: match self.surface {
                Some("Textured PEI Plate") => Surface::TexturedPei,
                Some("High Temp Plate") => Surface::SmoothPei,
                Some("Graphic Effect Plate") => Surface::GraphicEffect,
                _ => return Err(Blocker::Surface),
            },
            tool,
            nozzle_microns: self.uniform_nozzle()?,
            material: material.to_owned(),
            envelope,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPORT: &str = "; generated by OrcaSlicer\nTIMELAPSE_START\n\
        G90\nM83\nT0\nM140 S60\nM109 S210\nG0 X1 Y1 Z0.2\nG01 X5.0 Y2 E0.5\nTIMELAPSE_STOP\n\
        ; CONFIG_BLOCK_START\n; printer_model = Snapmaker U1\n; curr_bed_type = Textured PEI Plate\n\
        ; filament_type = PLA\n; nozzle_diameter = 0.4\n; gcode_flavor = klipper\n\
        ; CONFIG_BLOCK_END\n";

    #[test]
    fn surface_comes_only_from_a_single_explicit_u1_setting() {
        for (setting, surface) in [
            ("Textured PEI Plate", Surface::TexturedPei),
            ("High Temp Plate", Surface::SmoothPei),
            ("Graphic Effect Plate", Surface::GraphicEffect),
        ] {
            let file = EXPORT.replace("Textured PEI Plate", setting);
            assert_eq!(Slice::inspect(file.as_bytes()).unwrap().surface, surface);
        }
        for setting in ["", "Default Plate", "Cool Plate", "Smooth PEI Plate"] {
            let file = EXPORT.replace("Textured PEI Plate", setting);
            assert_eq!(Slice::inspect(file.as_bytes()), Err(Blocker::Surface));
        }
        let missing = EXPORT.replace("; curr_bed_type = Textured PEI Plate\n", "");
        assert_eq!(Slice::inspect(missing.as_bytes()), Err(Blocker::Surface));
        let duplicate = EXPORT.replace(
            "CONFIG_BLOCK_END",
            "curr_bed_type = High Temp Plate\n; CONFIG_BLOCK_END",
        );
        assert_eq!(Slice::inspect(duplicate.as_bytes()), Err(Blocker::Profile));
    }

    #[test]
    fn reads_one_explicit_tool_without_counting_comments_or_heater_parameters() {
        for microns in [200, 400, 600, 800] {
            let mm = f64::from(microns) / 1000.0;
            let text = EXPORT
                .replace(" = 0.4", &format!(" = {mm}"))
                .replace("T0\n", "; T1\nM104 S0 T3\n t0 ; T3\n");
            let slice = Slice::inspect(text.as_bytes()).unwrap();
            assert_eq!(slice.tool, 0);
            assert_eq!(slice.nozzle_microns.get(), microns);
            assert_eq!(slice.material, "PLA");
        }
    }

    #[test]
    fn incomplete_ambiguous_or_foreign_profile_is_not_evidence() {
        for (field, changed) in [
            ("CONFIG_BLOCK_END", ""),
            (
                "CONFIG_BLOCK_START",
                "CONFIG_BLOCK_START\n; CONFIG_BLOCK_START",
            ),
            ("CONFIG_BLOCK_START", "CONFIG_BLOCK_START\nG28"),
            ("Snapmaker U1", "other"),
            (
                "Snapmaker U1",
                "Snapmaker U1\n; printer_model = Snapmaker U1",
            ),
            ("Snapmaker U1", "Snapmaker U1\0"),
            ("TIMELAPSE_START", "; filament_type = ABS"),
        ] {
            assert_eq!(
                Slice::inspect(EXPORT.replace(field, changed).as_bytes()),
                Err(Blocker::Profile)
            );
        }
        assert_eq!(Slice::inspect(&[255]), Err(Blocker::Profile));
    }

    #[test]
    fn unsupported_or_ambiguous_tools_and_parameters_block_review() {
        for code in [
            "",
            "T4",
            "T0\nT1",
            "T0 S1",
            "N1 T0",
            "T0\nACTIVATE_EXTRUDER EXTRUDER=extruder2",
            "T0\nSET_PRINT_EXTRUDER_MAP CONFIG_EXTRUDER=0 MAP_EXTRUDER=2",
            "G1 E1\nT0",
        ] {
            assert_eq!(
                Slice::inspect(EXPORT.replace("T0", code).as_bytes()),
                Err(Blocker::Tool)
            );
        }
        for (field, changed) in [
            ("0.4", "0.45"),
            ("0.4", "0.4,0.4,0.6,0.4"),
            ("0.4", "0.4,0.4"),
            ("PLA", "NONE"),
            ("PLA", "PLA;ABS;PLA;ASA;PETG"),
            ("PLA", "\"PLA\""),
            ("filament_type", "no_type"),
            ("nozzle_diameter", "no_size"),
        ] {
            assert_eq!(
                Slice::inspect(EXPORT.replace(field, changed).as_bytes()),
                Err(Blocker::Settings)
            );
        }
        assert_eq!(
            Slice::inspect(EXPORT.replace("E0.5", "E0").as_bytes()),
            Err(Blocker::Tool)
        );
    }
}
