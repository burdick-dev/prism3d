import { describe, expect, test } from "bun:test";
import { type DryingRun, pickedDetail, runSource, runTitle, runValue, soFar } from "../drying";

const going: DryingRun = {
  id: "ams",
  place: { code: "h3c-a", name: "h3c A" },
  started_at: new Date(2026, 11, 12, 9, 0).toISOString(),
  temperature_celsius: 55,
  hours: null,
  notes: null,
  updated_at: "2026-12-12T09:00:00Z",
  from_ams: true,
  automatic_session_id: null,
  target_temperature_celsius: null,
  target_seconds: null,
  peak_temperature_celsius: null,
  detected_finish: false,
  corrected: false,
  session_peak_watts: null,
  session_energy_kwh: null,
  unit: "AMS 3H",
  spools: [{ code: "K7Q2M", color: "Aqua Blue" }],
};

describe("a run an AMS records", () => {
  test("while it goes on it reads its start day, the AMS as the printer names it, and the time so far", () => {
    const later = new Date(2026, 11, 12, 10, 20, 59);
    expect(runTitle(going, later)).toBe("Today · AMS 3H");
    expect(runTitle(going, new Date(2026, 11, 13, 1, 0))).toBe("Dec 12 · AMS 3H");
    expect(runValue(going, later)).toBe("55 °C · 1 h 20 m so far");
    expect(runSource(going, true)).toBe("Drying now · from the AMS");
  });

  test("the time so far is whole minutes, and never less than none", () => {
    const start = new Date(2026, 11, 12, 9, 0).toISOString();
    expect(soFar(start, new Date(2026, 11, 12, 9, 45, 30))).toBe("45 m");
    expect(soFar(start, new Date(2026, 11, 12, 11, 0))).toBe("2 h 0 m");
    expect(soFar(start, new Date(2026, 11, 12, 8, 0))).toBe("0 m");
  });

  test("once ended it reads its place and length, and says it came from the AMS", () => {
    const ended = { ...going, hours: 3 };
    expect(runTitle(ended)).toBe("Dec 12 · h3c A");
    expect(runValue(ended)).toBe("55 °C · 3 h");
    expect([runSource(ended, false), runSource(ended, true)]).toEqual(["Recorded from the AMS", "From the AMS"]);
    expect(runSource({ ...ended, from_ams: false }, false)).toBe("Typed by a person");
  });
});

describe("a picked spool in Record drying", () => {
  const filament = { id: "jayo", brand: "JAYO", name: "PLA+ 2.0", material: "PLA", diameters: [1.75] };
  const picked = (drying: { temperature: number | null; hours: number | null } | null) => ({
    code: "M2FZC",
    color: null,
    filament: { ...filament, drying },
  });

  test("reads the catalog's drying, or as much of it as the catalog has", () => {
    expect(pickedDetail(picked({ temperature: 50, hours: 6 }))).toBe("JAYO PLA+ 2.0 · catalog 50 °C for 6 h");
    expect(pickedDetail(picked({ temperature: 50, hours: null }))).toBe("JAYO PLA+ 2.0 · catalog 50 °C");
    expect(pickedDetail(picked({ temperature: null, hours: 6 }))).toBe("JAYO PLA+ 2.0 · catalog 6 h");
    expect(pickedDetail(picked({ temperature: null, hours: null }))).toBe("JAYO PLA+ 2.0");
    expect(pickedDetail({ code: "M2FZC", color: null, filament: null })).toBe("Not in the catalog");
  });
});
