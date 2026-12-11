import { describe, expect, test } from "bun:test";
import { drySetting } from "../settings";

describe("drying on a filament's page", () => {
  test("reads as its temperature and hours, either alone, or a dash", () => {
    expect(drySetting({ temperature: 55, hours: 6 })).toEqual(["55", "°C for 6 h"]);
    expect(drySetting({ temperature: 55, hours: null })).toEqual(["55", "°C"]);
    expect(drySetting({ temperature: null, hours: 8 })).toEqual(["8", "h"]);
    expect(drySetting({ temperature: null, hours: null })).toEqual(["—", ""]);
    expect(drySetting(null)).toEqual(["—", ""]);
  });
});
