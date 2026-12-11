import { describe, expect, test } from "bun:test";
import { fanSeries, gaps, heaterSeries, runs, tick, ticks } from "../history";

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

describe("times along a graph", () => {
  const hour = 60 * 60;
  test("a day or less by the clock, two days by day and clock, and longer by day", () => {
    const at = 1_700_000_000;
    expect(tick(at, 24 * hour)).toMatch(/^\d\d:\d\d$/);
    expect(tick(at, 48 * hour)).toMatch(/^(Sun|Mon|Tue|Wed|Thu|Fri|Sat) \d\d:\d\d$/);
    expect(tick(at, 7 * 24 * hour)).toMatch(/^(Sun|Mon|Tue|Wed|Thu|Fri|Sat)$/);
  });

  test("a stretch with no readings runs from the reading before it to the one after, or to the end", () => {
    const points = [
      { at: 0, value: 20, target: null },
      { at: 61, value: null, target: null },
      { at: 600, value: 21, target: null },
    ];
    expect(gaps(points, 900)).toEqual([[0, 600]]);
    expect(
      gaps(
        points.filter((point) => point.value != null),
        900,
      ),
    ).toEqual([]);
    expect(gaps(points.slice(0, 2), 900)).toEqual([[0, 900]]);
  });
});
