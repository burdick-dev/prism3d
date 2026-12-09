import { describe, expect, test } from "bun:test";
import { fanSeries, heaterSeries, runs, ticks } from "../history";

describe("the graph's axis", () => {
  test("covers every reading and target with three or four round ticks", () => {
    expect(ticks([25, 45, 60, 62, 65], false)).toEqual([20, 40, 60, 80]);
    expect(ticks([27, 220, 222], false)).toEqual([0, 100, 200, 300]);
  });

  test("never more than four ticks, even when rounding out would add a step", () => {
    expect(ticks([19, 81], false)).toEqual([0, 50, 100]);
  });

  test("a flat line still gets a span, so it does not sit on an edge", () => {
    const flat = ticks([220, 220], false);
    expect(flat[0]).toBeLessThan(220);
    expect(flat[flat.length - 1]).toBeGreaterThan(220);
  });

  test("a fan's percent always runs from 0 to 100", () => {
    expect(ticks([80], true)).toEqual([0, 50, 100]);
  });
});

describe("the line", () => {
  test("breaks where the series had no reading", () => {
    const point = (at: number, value: number | null) => ({ at, value, target: null });
    const broken = runs([point(0, 1), point(1, 2), point(2, null), point(3, 4)]);
    expect(broken.map((run) => run.map((each) => each.at))).toEqual([[0, 1], [3]]);
  });
});

describe("which series a panel shows", () => {
  test("a heater by its name, an unnamed nozzle as nozzle, and a fan by its label", () => {
    expect(heaterSeries({ label: "Left", value: 200, heater: "Left" })).toBe("Left");
    expect(heaterSeries({ label: "Bed", value: 60, heater: "bed" })).toBe("bed");
    expect(heaterSeries({ label: "Nozzle", value: 200 })).toBe("nozzle");
    expect(fanSeries("Part")).toBe("fan:Part");
  });
});
