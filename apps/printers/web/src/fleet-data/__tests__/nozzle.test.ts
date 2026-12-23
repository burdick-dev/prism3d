import { describe, expect, test } from "bun:test";
import type { NozzleInfo } from "../details";
import { describes, filamentText, nozzleRows, nozzleStatus, nozzleSummary, tileStatus } from "../nozzle";

const right: NozzleInfo = {
  diameter: 0.4,
  material: "Hardened steel",
  flow: "Standard",
  wear: 128,
  max_temp: 350,
  serial: "fixture-nozzle-7",
  filament: "Generic PETG",
  filament_id: "GFG99",
  filament_color: "#D9D9D6",
};

describe("nozzle details", () => {
  test("list what the nozzle reports, in order, with units", () => {
    expect(nozzleRows(right)).toEqual([
      ["Diameter", "0.4 mm"],
      ["Type", "Hardened steel"],
      ["Flow", "Standard"],
      ["Wear", "128%"],
      ["Max temperature", "350°"],
      ["Serial", "fixture-nozzle-7"],
    ]);
  });

  test("leave out what a nozzle does not report", () => {
    const klipper: NozzleInfo = { ...right, material: null, flow: null, wear: null, serial: null };
    expect(nozzleRows(klipper)).toEqual([
      ["Diameter", "0.4 mm"],
      ["Max temperature", "350°"],
    ]);
    expect(nozzleRows(undefined)).toEqual([]);
  });

  test("name the status, and mark a tile In use or Idle only when there are several", () => {
    expect(nozzleStatus("docked")).toBe("Docked");
    expect(nozzleStatus("unknown")).toBeNull();
    expect(tileStatus(true, true)).toBe("in_use");
    expect(tileStatus(false, true)).toBe("idle");
    expect(tileStatus(true, false)).toBeUndefined();
  });

  test("sum up the nozzle for a screen reader", () => {
    expect(nozzleSummary("Right", "in_use", right)).toBe("Right, In use, 0.4 mm, Hardened steel");
    expect(nozzleSummary("Nozzle", undefined, undefined)).toBe("Nozzle");
  });

  test("filament alone opens nozzle details and is named by product, identifier, or color in that order", () => {
    const filamentOnly = {
      ...right,
      diameter: null,
      material: null,
      flow: null,
      wear: null,
      max_temp: null,
      serial: null,
    };
    expect(describes(filamentOnly)).toBe(true);
    expect(filamentText(filamentOnly)).toBe("Generic PETG");
    expect(filamentText({ ...filamentOnly, filament: null })).toBe("GFG99");
    expect(filamentText({ ...filamentOnly, filament: null, filament_id: null })).toBe("#D9D9D6");
    expect(describes({ ...filamentOnly, filament: null, filament_id: null, filament_color: null })).toBe(false);
    expect(describes(undefined)).toBe(false);
  });
});
