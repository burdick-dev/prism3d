use super::super::{Blocker, Slice};
use rust_decimal::Decimal;

const SETUP: &str =
    "PRINT_START\nG28 X Y\nG90\nM83\nM104 T0 S140\nT0\nM190 S60\nM109 S225\nG0 X10 Y1 Z0.2";
const CONFIG: &str = "; CONFIG_BLOCK_START\n; printer_model = Snapmaker U1\n\
    ; curr_bed_type = Textured PEI Plate\n\
    ; filament_type = PLA\n; nozzle_diameter = 0.4\n; CONFIG_BLOCK_END";

fn inspect(commands: &str) -> Result<Slice, Blocker> {
    Slice::inspect(format!("{commands}\n{CONFIG}\n").as_bytes())
}

fn stage(commands: &str) -> Result<Slice, Blocker> {
    inspect(&format!("{SETUP}\nG1 X20 E1\n{commands}"))
}

#[test]
fn explicit_linear_endpoints_and_all_targets_survive_later_resets() {
    let slice = stage(
        "M104 T0 S300\nM140 S100\nG92 E0\nM82\nG01 X0.5 Y271 Z0 E1\n\
         G91\nG1 X269.9 Y-270 Z270 E0.2\nG1 X0.1\nG90\n\
         M104 S205\nG1 X25 E2\nM104 T0 S0 A0\nM140 S0\nPRINT_END",
    )
    .unwrap();
    let e = slice.envelope;
    assert_eq!(e.xyz[0].low, Decimal::new(5, 1));
    assert_eq!(e.xyz[0].high, Decimal::new(2705, 1));
    assert_eq!(e.xyz[1].low, Decimal::ONE);
    assert_eq!(e.xyz[1].high, Decimal::from(271));
    assert_eq!(e.xyz[2].low, Decimal::ZERO);
    assert_eq!(e.xyz[2].high, Decimal::from(270));
    assert_eq!(e.nozzles[0].unwrap().low, Decimal::from(140));
    assert_eq!(e.nozzles[0].unwrap().high, Decimal::from(300));
    assert_eq!(e.extrusion.low, Decimal::from(205));
    assert_eq!(e.bed.unwrap().high, Decimal::from(100));
}

#[test]
fn bounds_cover_travel_and_relative_moves_even_if_later_moves_return_inside() {
    for code in [
        "G0 X270.5001",
        "G1 X0.499",
        "G1 Y271.1",
        "G1 Y0.99",
        "G0 Z-0.001",
        "G1 Z270.001",
        "G91\nG1 X250.5\nG1 X0.0001",
    ] {
        let moves = format!("{code}\nG90\nG0 X30 Y30 Z5\n; max_layer_z = 5");
        assert_eq!(stage(&moves), Err(Blocker::Volume), "{code}");
    }
}

#[test]
fn unknown_positions_arcs_and_unsupported_coordinate_changes_are_not_guessed() {
    for code in [
        "G2 X25 Y25 I150 J0",
        "G03 X25 Y25 R200",
        "G20",
        "G92 X0",
        "G92",
        "G90 X1",
        "G28 Z Z_OFFSET -0.07",
        "G28\nG91\nG0 Y1",
        "G28\nG90\nG1 X2 E1",
        "G1 X12 X13",
        "G1 Ynan",
        "G1 X3e3",
        "G0 F0",
        "G1 X1Y1",
        "G1X500",
        "G1 X200000000000000000000",
        "G1 ☃",
        "M82\nG1 E3",
        "SET_GCODE_OFFSET Z=1",
        "RESTORE_GCODE_STATE MOVE=1",
        "PRINT_START BED_TEMP=200",
    ] {
        assert_eq!(stage(code), Err(Blocker::Motion), "{code}");
    }
    assert_eq!(inspect("G0 X2\nG90"), Err(Blocker::Motion));
    let no_mode = format!("{}\nG1 X30 E1", SETUP.replace("M83", ""));
    assert_eq!(inspect(&no_mode), Err(Blocker::Motion));
}

#[test]
fn reject_ambiguous_or_out_of_range_heating_even_after_the_last_extrusion() {
    for code in [
        "M104 S1 S200",
        "M109",
        "M104 S250 A2",
        "M109 R205",
        "M104 SNaN",
        "M190 S75 R60",
        "M140",
        "M141 S45",
        "SET_HEATER_TEMPERATURE HEATER=extruder TARGET=310",
        "M104 S0\nG1 X60 E1",
        "SM_PRINT_EXTRUDER_PREHEAT EXTRUDER=1 TEMP=310",
        "SM_PRINT_EXTRUDER_PREHEAT EXTRUDER=7 TEMP=140",
    ] {
        assert_eq!(stage(code), Err(Blocker::Heating), "{code}");
    }
    for code in ["M104 S300.01", "M109 S-1"] {
        assert_eq!(stage(code), Err(Blocker::Hotend));
    }
    for code in ["M140 S100.1", "M190 S-1"] {
        assert_eq!(stage(code), Err(Blocker::Bed));
    }
    for code in ["M104 T1 S240", "M109 T4 S0"] {
        assert_eq!(stage(code), Err(Blocker::Tool));
    }
    assert_eq!(
        inspect("G90\nM83\nT0\nG1 X1 Y1 Z1 E1"),
        Err(Blocker::Heating)
    );
    let code = format!("{}\nG1 X20 E1", SETUP.replace("M190 S60", "M140 S0"));
    assert_eq!(inspect(&code).unwrap().envelope.bed, None);
    assert_eq!(inspect(&code.replace("M140 S0", "")), Err(Blocker::Heating));
}

#[test]
fn profile_preheat_is_counted_separately_from_print_targets() {
    let slice = stage("SM_PRINT_EXTRUDER_PREHEAT EXTRUDER=1 TEMP=140\nM104 T1 S0 A0").unwrap();
    assert_eq!(slice.envelope.nozzles[1].unwrap().high, Decimal::from(140));
    assert_eq!(slice.envelope.extrusion.low, Decimal::from(225));
}
