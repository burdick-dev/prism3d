import { describe, expect, test } from "bun:test";
import { printer } from "../../__tests__/fixtures";
import { fanChoices, heaterChoices } from "../presets";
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

const labels = (choices: { chips: { label: string }[] }) => choices.chips.map((chip) => chip.label);

describe("a heater's choices", () => {
  test("start at the loaded filament's temperature, offered first with its colour, then Off and other materials", () => {
    const choices = heaterChoices(loaded, "Right", 0);
    expect(choices.start).toBe(210);
    expect(choices.chips[0]).toEqual({ label: "PLA · 210°", value: 210, color: "#1F4FBF" });
    expect(labels(choices)).toEqual(["PLA · 210°", "Off", "PETG 250°", "ABS 260°"]);
    expect(choices.note).toBe("Starts at the loaded filament's temperature. Up to 300 °C for this nozzle.");
  });

  test("without a known filament start at the target, with Off first", () => {
    const choices = heaterChoices(loaded, "Left", 215);
    expect(choices.start).toBe(215);
    expect(labels(choices)).toEqual(["Off", "PLA 220°", "PETG 250°", "ABS 260°"]);
    expect(choices.note).toBe("Up to 300 °C for this nozzle.");
    expect(heaterChoices(loaded, "Left", null).start).toBe(0);
  });

  test("give the bed the active toolhead's filament, and the chamber fixed values", () => {
    expect(labels(heaterChoices(loaded, "bed", null))).toEqual(["PLA · 40°", "Off", "PETG 75°", "ABS 90°"]);
    expect(labels(heaterChoices(printer(), "bed", null))).toEqual(["Off", "PLA 55°", "PETG 75°", "ABS 90°"]);
    const chamber = heaterChoices(loaded, "chamber", null);
    expect(labels(chamber)).toEqual(["Off", "35°", "45°", "60°"]);
    expect(chamber.note).toBe("Up to 65 °C for the chamber.");
  });

  test("never offer more than the heater allows", () => {
    const capped = printer({
      slots: [pla],
      toolheads: [
        { label: "T1", temperature: 22, target: 0, active: true, nozzle: { ...nozzle("GFA00"), max_temp: 240 } },
      ],
    });
    const choices = heaterChoices(capped, "T1", 0);
    expect(choices.limit).toBe(240);
    expect(labels(choices)).toEqual(["PLA · 210°", "Off"]);
  });

  test("a material the filament belongs to is not offered twice", () => {
    const silk = printer({ ...loaded, slots: [{ ...pla, material: "PLA Silk+" }] });
    expect(labels(heaterChoices(silk, "Right", 0))).toEqual(["PLA Silk+ · 210°", "Off", "PETG 250°", "ABS 260°"]);
  });
});

test("a fan's choices start at its speed and go up to 100%", () => {
  const choices = fanChoices(42.4);
  expect(choices.start).toBe(42);
  expect(labels(choices)).toEqual(["Off", "50%", "75%", "100%"]);
  expect(choices.limit).toBe(100);
});
