import { describe, expect, test } from "bun:test";
import type { NozzleInfo } from "../details";
import { nozzleRows, nozzleStatus, nozzleSummary, tileStatus } from "../nozzle";

const right: NozzleInfo = {
  diameter: 0.4,
  material: "Hardened steel",
  flow: "Standard",
  wear: 128,
  max_temp: 350,
  serial: "20D06A611028206",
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
      ["Serial", "20D06A611028206"],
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
});
