import { describe, expect, test } from "bun:test";
import { printer } from "../../__tests__/fixtures";
import { presets } from "../presets";
import type { Slot } from "../printers";

const pla: Slot = {
  index: 1,
  loaded: true,
  material: "PLA",
  color: "#1F4FBF",
  filament: {
    name: "PLA Basic",
    color_name: null,
    id: "GFA00",
    nozzle_min: 190,
    nozzle_max: 230,
    k: null,
    bed_min: 35,
    bed_max: 45,
  },
};
const nozzle = (filament_id: string | null) => ({
  diameter: 0.4,
  material: null,
  flow: null,
  wear: null,
  max_temp: null,
  serial: null,
  filament: null,
  filament_id,
  filament_color: null,
});
const loaded = printer({
  slots: [pla],
  toolheads: [
    { label: "Left", temperature: 23, target: 0, active: false, nozzle: nozzle(null) },
    { label: "Right", temperature: 28, target: 0, active: true, nozzle: nozzle("GFA00") },
  ],
});

describe("temperature presets", () => {
  test("come from the range of the filament the nozzle holds", () => {
    expect(presets(loaded, "Right")).toEqual({ values: [190, 210, 230], source: "PLA Basic · range 190–230°" });
  });

  test("fall back to a fixed set when the nozzle's filament is unknown", () => {
    expect(presets(loaded, "Left")).toEqual({ values: [220, 260], source: null });
  });

  test("give the bed the active toolhead's filament range, and the chamber a fixed set", () => {
    expect(presets(loaded, "bed")).toEqual({ values: [35, 40, 45], source: "PLA Basic · range 35–45°" });
    expect(presets(printer(), "bed")).toEqual({ values: [55, 75, 90], source: null });
    expect(presets(loaded, "chamber")).toEqual({ values: [35, 45, 60], source: null });
  });

  test("never offer more than the heater allows", () => {
    const capped = printer({
      slots: [pla],
      toolheads: [
        { label: "T1", temperature: 22, target: 0, active: true, nozzle: { ...nozzle("GFA00"), max_temp: 220 } },
      ],
    });
    expect(presets(capped, "T1").values).toEqual([190, 210]);
  });
});
