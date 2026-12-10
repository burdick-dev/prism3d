import { useId } from "react";
import type { Choices } from "../data/presets";

/** Degrees or percent each press of − or + moves the value. */
export const step = 5;

/**
 * What the field holds, judged against `choices`: whether it is a number, the whole value,
 * whether it is below the floor (and not 0, which is off), and whether it differs from now.
 */
export function judge(entered: string, choices: Choices) {
  const value = entered.trim() === "" ? Number.NaN : Number(entered);
  const valid = Number.isFinite(value);
  const whole = valid ? Math.round(value) : 0;
  const low = valid && whole !== 0 && whole < choices.floor;
  // Where the setter opens counts as a change: Off for a faulty heater is worth sending even
  // when the heater's target is unknown, as the bed's is.
  const changed = valid && (whole !== choices.start || whole === choices.opens);
  return { valid, whole, low, ready: changed && !low && whole >= 0 };
}

/**
 * What the setter shows: what was typed or picked, unless there is nothing to step to, and
 * otherwise where `choices` opens. A heater found faulty while its setter is open drops what was
 * picked and shows Off.
 */
export function shownValue(draft: string | null, choices: Choices) {
  if (draft !== null && choices.limit > 0) return draft;
  return String(choices.opens ?? choices.start);
}

/**
 * One press of − or + from `whole`: between off and the floor there is nothing, so − goes to off
 * and + goes to the first step at or above the floor.
 */
export function stepFrom(whole: number, by: number, choices: Choices) {
  const next = Math.min(choices.limit, Math.max(0, whole + by));
  if (next === 0 || next >= choices.floor) return next;
  return by > 0 ? Math.min(choices.limit, Math.ceil(choices.floor / step) * step) : 0;
}

/** The presets, the one matching `value` chosen, and a Custom chip when it matches none. */
export function Presets({
  chips,
  value,
  busy,
  onPick,
}: {
  chips: Choices["chips"];
  value: number | null;
  busy: boolean;
  onPick: (value: number) => void;
}) {
  const matched = chips.some((chip) => chip.value === value);
  return (
    <div className="chips">
      {chips.map((chip) => (
        <button
          key={chip.label}
          type="button"
          aria-pressed={chip.value === value}
          disabled={busy}
          onClick={() => onPick(chip.value)}
        >
          {chip.color ? <i style={{ background: chip.color }} aria-hidden="true" /> : null}
          {chip.label}
        </button>
      ))}
      {value != null && !matched ? <span className="custom">Custom</span> : null}
    </div>
  );
}

/** − value +: each press moves the value by `step`, and the field takes any value typed. */
export function Stepper({
  unit,
  entered,
  limit,
  busy,
  onEnter,
  onMove,
}: {
  unit: "°" | "%";
  entered: string;
  limit: number;
  busy: boolean;
  onEnter: (entered: string) => void;
  onMove: (by: number) => void;
}) {
  const field = useId();
  // With nowhere to step to, such as a heater that can only be turned off, there is no stepper.
  if (limit === 0) return null;
  return (
    <div className="stepper">
      <button type="button" aria-label={`Lower by ${step}${unit}`} disabled={busy} onClick={() => onMove(-step)}>
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
          <path d="M3.5 8h9" />
        </svg>
      </button>
      <label htmlFor={field}>
        <input
          id={field}
          type="number"
          inputMode="numeric"
          min={0}
          max={limit}
          step="any"
          value={entered}
          aria-label={unit === "%" ? "Fan speed in percent" : "Temperature in degrees"}
          onChange={(event) => onEnter(event.target.value)}
        />
        <span aria-hidden="true">{unit === "%" ? "%" : "°C"}</span>
      </label>
      <button type="button" aria-label={`Raise by ${step}${unit}`} disabled={busy} onClick={() => onMove(step)}>
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
          <path d="M8 3.5v9M3.5 8h9" />
        </svg>
      </button>
    </div>
  );
}
