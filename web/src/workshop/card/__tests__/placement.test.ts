import { describe, expect, test } from "bun:test";
import { place } from "../placement";

const window = { width: 1000, height: 800 };
/** A 100px-wide tile whose top is at `top`, 80px high, centered at x=500. */
const tile = (top: number, left = 450) => ({ top, bottom: top + 80, left, width: 100 });
const setter = { width: 300, height: 240 };

describe("a popover", () => {
  test("opens on its preferred side when it fits there, with that side's room", () => {
    expect(place(tile(100), setter, window, "below")).toEqual({ shift: 0, flipped: false, room: 604 });
    expect(place(tile(500), setter, window, "above")).toEqual({ shift: 0, flipped: false, room: 484 });
  });

  test("opens on the other side when only that side fits", () => {
    expect(place(tile(600), setter, window, "below")).toEqual({ shift: 0, flipped: true, room: 584 });
    expect(place(tile(50), setter, window, "above")).toEqual({ shift: 0, flipped: true, room: 654 });
  });

  test("takes the side with more room when neither fits, and never more than that room", () => {
    const short = { width: 1000, height: 400 };
    // 150px above the tile, 170px below it: below wins, and scrolls within 154px.
    expect(place(tile(150), setter, short, "below")).toEqual({ shift: 0, flipped: false, room: 154 });
    // 200px above, 120px below: above wins, so its top stays inside the window.
    expect(place(tile(200), setter, short, "below")).toEqual({ shift: 0, flipped: true, room: 184 });
    expect(place(tile(200), setter, short, "above")).toEqual({ shift: 0, flipped: false, room: 184 });
  });

  test("moves sideways to stay inside the window", () => {
    expect(place(tile(100, 0), setter, window, "below").shift).toBe(108);
    expect(place(tile(100, 900), setter, window, "below").shift).toBe(-108);
  });
});
