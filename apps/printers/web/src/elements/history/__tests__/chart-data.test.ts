import { describe, expect, test } from "bun:test";
import { gaps, nearestReading, runs, tick, ticks, trace } from "../chart-data";

describe("the graph's axis", () => {
  test("covers every reading and target with three or four round ticks", () => {
    expect(ticks([25, 45, 60, 62, 65], false)).toEqual([20, 40, 60, 80]);
    expect(ticks([27, 220, 222], false)).toEqual([0, 100, 200, 300]);
  });

  test("never has more than four ticks, even when rounding out would add a step", () => {
    expect(ticks([19, 81], false)).toEqual([0, 50, 100]);
  });

  test("a flat line still gets a span, so it does not sit on an edge", () => {
    expect(ticks([220, 220], false)).toEqual([215, 220, 225]);
  });

  test("a fan's percent always runs from 0 to 100", () => {
    expect(ticks([80], true)).toEqual([0, 50, 100]);
  });
});

const point = (at: number, value: number | null) => ({ at, value, target: null });

test("the line breaks where the series had no reading", () => {
  const broken = runs([point(0, 1), point(1, 2), point(2, null), point(3, 4)]);
  expect(broken.map((run) => run.map((each) => each.at))).toEqual([[0, 1], [3]]);
});

test("the graph shades a gap through the next reading, or through now if there has been none", () => {
  expect(gaps([point(0, 20), point(61, null), point(600, 21)], 900)).toEqual([[0, 600]]);
  expect(gaps([point(0, 20), point(600, 21)], 900)).toEqual([]);
  expect(gaps([point(0, 20), point(61, null)], 900)).toEqual([[0, 900]]);
});

test("targets and fans hold their settings instead of interpolating like temperatures", () => {
  const readings = [
    { at: 0, value: 20, target: null },
    { at: 60, value: 50, target: null },
  ];
  const position = (value: number) => value;
  expect(trace(readings, position, position, true)).toBe("M0,20H60V50");
  expect(trace(readings, position, position, false)).toBe("M0,20L60,50");
});

test("the pointer picks the closest actual reading", () => {
  const readings = [
    { at: 0, value: 20, target: 50 },
    { at: 60, value: 50, target: 50 },
  ];
  expect(nearestReading(readings, 45)).toEqual({ at: 60, value: 50, target: 50 });
});

const HOUR = 60 * 60;
test.each([
  [24 * HOUR, "08:05"],
  [24 * HOUR + 1, "Tue 08:05"],
  [48 * HOUR, "Tue 08:05"],
  [48 * HOUR + 1, "Tue"],
])("a span of %d seconds labels a Tuesday sample as %s", (span, label) => {
  const at = new Date(2026, 11, 8, 8, 5).getTime() / 1000;
  expect(tick(at, span)).toBe(label);
});
