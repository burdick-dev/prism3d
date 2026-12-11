import type { Reading } from "./readings";

/** A tile's line under its reading, such as "active · at 220°", its colour, and whether it is at its target. */
export type Caption = { text: string; tone?: "heat" | "cool"; at?: boolean };

/** How near a reading must be to its target to be at it, in degrees. */
const near = 2;
/** Above this, a heater that is off is still cooling down. */
const warm = 45;

/**
 * The line under a temperature tile: "at 220°" when it has reached its target, "→ 65°" while it
 * heats (heat) or cools (cool) towards it, "off" or "cooling" with no target, and "no target"
 * for a reading with no heater. A target the printer does not report adds nothing.
 */
export function readingCaption(reading: Reading, hasHeater: boolean): Caption | null {
  const caption = targetCaption(reading, hasHeater);
  const active = reading.active && reading.several ? "active" : null;
  if (!caption) return active ? { text: active } : null;
  return active ? { ...caption, text: `${active} · ${caption.text}` } : caption;
}

function targetCaption({ value, target }: Reading, hasHeater: boolean): Caption | null {
  if (target == null) return hasHeater ? null : { text: "no target" };
  if (target <= 0) return value > warm ? { text: "cooling", tone: "cool" } : { text: "off" };
  const goal = Math.round(target);
  if (Math.abs(value - target) <= near) return { text: `at ${goal}°`, at: true };
  return { text: `→ ${goal}°`, tone: value < target ? "heat" : "cool" };
}

/** "45 m" or "2 h 5 m": how long a job ran, to the minute. */
export function duration(seconds: number) {
  const minutes = Math.max(1, Math.round(seconds / 60));
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (hours === 0) return `${minutes} m`;
  return rest === 0 ? `${hours} h` : `${hours} h ${rest} m`;
}

/** "Took 45 m" or "Took 2 h 5 m", for a finished job. */
export function took(seconds: number) {
  return `Took ${duration(seconds)}`;
}

/** "19:52": a Unix time on the reader's own clock. */
export function clockAt(seconds: number) {
  return new Date(seconds * 1000).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
}

/** "done 19:40": the clock time `seconds` from `now`, in the reader's own clock format. */
export function doneAt(seconds: number, now: Date = new Date()) {
  const done = new Date(now.getTime() + seconds * 1000);
  return `done ${done.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}`;
}
