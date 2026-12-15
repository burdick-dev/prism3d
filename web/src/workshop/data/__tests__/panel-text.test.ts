import { describe, expect, test } from "bun:test";
import { printer } from "../../__tests__/fixtures";
import { type NozzleInfo, noDetails } from "../details";
import { actionLabel, chamberRows, nozzleRows, panelReading, panelTitle } from "../panel-text";

const reading = (value: number, target: number | null | undefined) => ({ label: "Bed", value, target });

describe("a panel's reading", () => {
  test("says whether the heater is at its target, heating or cooling, with the target in the heat or cool color", () => {
    expect(panelReading(reading(219, 220), true)).toEqual({ target: 220, caption: "At target" });
    expect(panelReading(reading(62, 65), true)).toEqual({ target: 65, tone: "heat", caption: "Heating" });
    expect(panelReading(reading(80, 60), true)).toEqual({ target: 60, tone: "cool", caption: "Cooling" });
  });

  test("an Off heater is Off, or Cooling while still hot, with no target beside the reading", () => {
    expect(panelReading(reading(38, 0), true)).toEqual({ target: null, caption: "Off" });
    expect(panelReading(reading(120, 0), true)).toEqual({ target: null, tone: "cool", caption: "Cooling" });
  });

  test("a target the printer does not report says nothing for a heater, and No target set for a sensor", () => {
    expect(panelReading(reading(41, null), true)).toEqual({ target: null, caption: null });
    expect(panelReading(reading(41, undefined), false)).toEqual({ target: null, caption: "No target set" });
  });
});

test("a panel is titled for its tile", () => {
  expect(panelTitle("Left")).toBe("Left nozzle");
  expect(panelTitle("Right")).toBe("Right nozzle");
  expect(panelTitle("Nozzle")).toBe("Nozzle");
  expect(panelTitle("T2")).toBe("T2");
  expect(panelTitle("Chamber")).toBe("Chamber");
});

describe("a nozzle's rows", () => {
  const nozzle: NozzleInfo = {
    diameter: 0.4,
    material: "Hardened steel",
    flow: "High flow",
    wear: 12,
    max_temp: 300,
    serial: "N1",
    filament: "PLA Basic",
    filament_id: "GFA00",
    filament_color: "#00AE42",
  };
  const fed = printer({
    toolheads: [{ label: "Left", temperature: 220, target: 220, active: true, nozzle }],
    slots: [
      {
        index: 1,
        unit: 0,
        loaded: true,
        material: "PLA",
        color: "#00AE42",
        filament: {
          name: "Bambu Basic",
          color_name: "Bambu Green",
          id: "GFA00",
          nozzle_min: 190,
          nozzle_max: 230,
          k: null,
        },
      },
    ],
    details: { ...noDetails, units: [{ name: "AMS 1", humidity: null, temperature: null }] },
  });

  test("give the diameter, the type with its flow, and the loaded filament with where it is", () => {
    expect(nozzleRows(fed, "Left", nozzle)).toEqual([
      { name: "Diameter", value: "0.4 mm" },
      { name: "Type", value: "Hardened steel", detail: "High flow" },
      { name: "Loaded", value: "PLA · Bambu Green", detail: "Bambu Basic · AMS 1 · slot 1", color: "#00AE42" },
    ]);
  });

  test("name a loaded support by the material it supports, and a slot of no material Loaded", () => {
    // Fed by the slot whose filament id the nozzle reports, which names no color.
    const fedWith = (material: string | null) =>
      printer({
        toolheads: [{ label: "Left", temperature: 220, target: 220, active: true, nozzle }],
        slots: [
          {
            index: 1,
            unit: 0,
            loaded: true,
            material,
            color: "#00AE42",
            filament: { name: null, color_name: null, id: "GFA00", nozzle_min: null, nozzle_max: null, k: null },
          },
        ],
        details: { ...noDetails, units: [{ name: "AMS 1", humidity: null, temperature: null }] },
      });
    expect(nozzleRows(fedWith("PLA-S"), "Left", nozzle)[2]).toMatchObject({ name: "Loaded", value: "PLA Support" });
    expect(nozzleRows(fedWith(null), "Left", nozzle)[2]).toMatchObject({ name: "Loaded", value: "Loaded" });
  });

  test("say Standard flow, and fall back to the filament the nozzle reports when no slot holds it", () => {
    const plain = { ...nozzle, flow: "Standard", filament_id: "GFX99" };
    expect(nozzleRows(printer(), "Left", plain).slice(1)).toEqual([
      { name: "Type", value: "Hardened steel", detail: "Standard flow" },
      { name: "Loaded", value: "PLA Basic", color: "#00AE42" },
    ]);
  });

  test("name a filament the nozzle gives only a color for by that color", () => {
    const colorOnly = { ...nozzle, filament: null, filament_id: null, filament_color: "#1F4FBF" };
    expect(nozzleRows(printer(), "Left", colorOnly).at(-1)).toEqual({
      name: "Loaded",
      value: "#1F4FBF",
      color: "#1F4FBF",
    });
  });

  test("leave out what the nozzle does not report", () => {
    const bare = { ...nozzle, diameter: null, material: null, filament: null, filament_id: null, filament_color: null };
    expect(nozzleRows(printer(), "Left", bare)).toEqual([]);
    expect(nozzleRows(printer(), "Left", undefined)).toEqual([]);
  });
});

test("the chamber says it has a heater only when Prism3D can set it", () => {
  expect(chamberRows(printer(), true)).toEqual([{ name: "Heater", value: "Built in", detail: "Up to 65 °C" }]);
  expect(chamberRows(printer(), false)).toEqual([]);
});

test("the setter's button says what the change does", () => {
  expect(actionLabel(260, 38, "°")).toBe("Heat to 260°");
  expect(actionLabel(40, 62, "°")).toBe("Cool to 40°");
  expect(actionLabel(0, 62, "°")).toBe("Turn off");
  expect(actionLabel(75, 80, "%")).toBe("Set to 75%");
});
