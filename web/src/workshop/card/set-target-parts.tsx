import { useId } from "react";
import type { Choices } from "../data/presets";

/** Degrees or percent each press of − or + moves the value. */
export const step = 5;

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
