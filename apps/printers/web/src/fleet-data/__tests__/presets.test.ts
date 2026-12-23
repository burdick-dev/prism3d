import { describe, expect, test } from "bun:test";
import { fanChoices, heaterChoices, offOnly, slotFeeding } from "../presets";
import type { Slot } from "../printers";
import { printer } from "./fixtures";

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
  test("start at the heater's target, so Off when it is off, and offer the loaded filament first with its color", () => {
    const choices = heaterChoices(loaded, "Right", 0);
    expect(choices.start).toBe(0);
    expect(choices.chips[0]).toEqual({ label: "PLA · 210°", value: 210, color: "#1F4FBF" });
    expect(labels(choices)).toEqual(["PLA · 210°", "Off", "PETG 250°", "ABS 260°"]);
    expect(choices.note).toBe("Up to 300 °C for this nozzle.");
    expect(heaterChoices(loaded, "Right", 210).start).toBe(210);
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

  test("a filament that wants more than the heater allows is offered at the limit, and no start passes it", () => {
    const hot = printer({
      slots: [pla],
      toolheads: [
        { label: "T1", temperature: 22, target: 0, active: true, nozzle: { ...nozzle("GFA00"), max_temp: 200 } },
      ],
    });
    const choices = heaterChoices(hot, "T1", 230);
    expect(choices.start).toBe(200);
    expect(choices.chips[0]).toEqual({ label: "PLA · 200°", value: 200, color: "#1F4FBF" });
  });

  test("take nothing between off and what is around the heater: the chamber, else the room", () => {
    expect(heaterChoices(loaded, "bed", null).floor).toBe(25);
    const warm = printer({ ...loaded, chamber_temp: 58.2 });
    const bed = heaterChoices(warm, "bed", null);
    expect(bed.floor).toBe(59);
    expect(labels(bed)).toEqual(["Off", "PETG 75°", "ABS 90°"]);
    expect(heaterChoices(warm, "chamber", null).floor).toBe(25);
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

test("a fault limits the heater to Off even when a filament preset would heat it", () => {
  const choices = offOnly(heaterChoices(loaded, "Right", 210), "Heater fault");
  expect(choices.chips.map(({ value }) => value)).toEqual([0]);
  expect(choices.opens).toBe(0);
  expect(choices.limit).toBe(0);
});

describe("the slot feeding a nozzle", () => {
  const twin: Slot = { ...pla, index: 2, color: "#D63B2F" };
  const nozzleWith = (filament_color: string | null) => ({ ...nozzle("GFA00"), filament_color });
  const two = (filament_color: string | null) =>
    printer({
      slots: [pla, twin],
      toolheads: [{ label: "T1", temperature: 22, target: 0, active: true, nozzle: nozzleWith(filament_color) }],
    });

  test("is the one slot with the filament's id", () => {
    expect(slotFeeding(loaded, "Right")).toBe(pla);
  });

  test("among slots with the same filament, is the one whose color the nozzle reports", () => {
    expect(slotFeeding(two("#d63b2fff"), "T1")).toBe(twin);
  });

  test("is unknown when the color does not say which", () => {
    expect(slotFeeding(two(null), "T1")).toBeUndefined();
    expect(slotFeeding(two("#00FF00"), "T1")).toBeUndefined();
  });
});
