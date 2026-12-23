import { expect, test } from "bun:test";
import { changePath, dragPoint, initialArea, nudge, validArea } from "../area";

test("clockwise in image coordinates, with enough room at all four turns", () => {
  expect(validArea(initialArea)).toBe(true);
  expect(validArea([initialArea[3], initialArea[2], initialArea[1], initialArea[0]])).toBe(false);
  expect(
    validArea([
      [0, 0],
      [1, 0],
      [0.3, 0.3],
      [0, 1],
    ]),
  ).toBe(false);
  expect(
    validArea([
      [0, 0],
      [1, 1],
      [0, 1],
      [1, 0],
    ]),
  ).toBe(false);
  expect(
    validArea([
      [0, 0],
      [1, 0],
      [1, 1],
      [0, 0.009],
    ]),
  ).toBe(false);
  expect(
    validArea([
      [0, 0],
      [1, 0],
      [1, 1],
      [0, 0.01],
    ]),
  ).toBe(true);
});

test("pointer deltas follow the displayed photo dimensions without moving beyond its edges", () => {
  const bounds = { width: 400, height: 200 };
  expect(dragPoint([0.5, 0.5], 100, -50, bounds)).toEqual([0.75, 0.25]);
  expect(dragPoint([0.75, 0.75], 200, -500, bounds)).toEqual([1, 0]);
  expect(nudge([0, 1], "ArrowLeft")).toEqual([0, 1]);
  expect(nudge([0, 1], "ArrowDown")).toEqual([0, 1]);
  expect(nudge([0, 1], "Tab")).toBeUndefined();
});

test("mark positions wrap every 160 columns, including the last row of the photo", () => {
  expect(changePath([0, 159, 160, 15999])).toBe("M0 0h1v1h-1zM159 0h1v1h-1zM0 1h1v1h-1zM159 99h1v1h-1z");
});
