import { describe, expect, test } from "bun:test";
import { clockAt, doneAt, readingCaption, took } from "../card-text";

const reading = (value: number, target?: number | null, active = false) => ({
  label: "Left",
  value,
  target,
  active,
  several: true,
});

describe("a temperature tile's caption", () => {
  test("says a heater has reached its target, or which way it is going", () => {
    expect(readingCaption(reading(219.6, 220), true)).toEqual({ text: "at 220°", at: true });
    expect(readingCaption(reading(62, 65), true)).toEqual({ text: "→ 65°", tone: "heat" });
    expect(readingCaption(reading(90, 60), true)).toEqual({ text: "→ 60°", tone: "cool" });
  });

  test("says a heater with no target is off, or cooling while it is still warm", () => {
    expect(readingCaption(reading(38, 0), true)).toEqual({ text: "off" });
    expect(readingCaption(reading(170, 0), true)).toEqual({ text: "cooling", tone: "cool" });
  });

  test("puts the active toolhead first, and says nothing for a target the printer does not report", () => {
    expect(readingCaption(reading(219.6, 220, true), true)).toEqual({ text: "active · at 220°", at: true });
    expect(readingCaption(reading(26, null, true), true)).toEqual({ text: "active" });
    expect(readingCaption(reading(24, null), true)).toBeNull();
  });

  test("says a reading with no heater has no target", () => {
    expect(readingCaption({ label: "Chamber", value: 41 }, false)).toEqual({ text: "no target" });
  });
});

describe("a job's times", () => {
  test("says how long a finished job took", () => {
    expect(took(2700)).toBe("Took 45 m");
    expect(took(7500)).toBe("Took 2 h 5 m");
    expect(took(7200)).toBe("Took 2 h");
    expect(took(10)).toBe("Took 1 m");
  });

  test("says when a job will be done, on the reader's clock", () => {
    const now = new Date(2026, 11, 8, 18, 10);
    const expected = new Date(2026, 11, 8, 19, 40).toLocaleTimeString(undefined, {
      hour: "numeric",
      minute: "2-digit",
    });
    expect(doneAt(5400, now)).toBe(`done ${expected}`);
  });

  test("converts the recorded finishing timestamp to the reader's local clock", () => {
    const ended = new Date("2026-12-08T19:40:00Z");
    expect(clockAt(1796758800)).toBe(ended.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" }));
  });
});
