import "./set-target.css";
import { type FormEvent, useEffect, useId, useRef, useState } from "react";
import { actionLabel } from "../data/panel-text";
import type { Choices } from "../data/presets";
import type { Outcome } from "../data/requests";

/** Degrees or percent each press of − or + moves the value. */
const step = 5;

/**
 * "Set temperature" or "Set speed", which opens to a − value + stepper, the presets, a line about
 * where the value started and how high it goes, and Cancel and the change itself (Figma,
 * Temperature panel). The value starts where `choices` says; the preset it matches is chosen,
 * and a Custom chip shows when it matches none. A refusal stays and says why; a change made
 * closes the panel. While `blocked` says why it cannot open, it shows that instead.
 */
export function SetTarget({
  name,
  unit,
  reading,
  choices,
  blocked,
  onSet,
  onDone,
}: {
  name: string;
  unit: "°" | "%";
  /** The value now, which says whether the change heats or cools. */
  reading: number;
  choices: Choices;
  blocked?: string;
  onSet: (value: number) => Promise<Outcome>;
  onDone: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [entered, setEntered] = useState(String(choices.start));
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const body = useId();
  const field = useId();
  /** False once the panel is gone, so a late answer cannot close a panel opened since. */
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  const value = entered.trim() === "" ? Number.NaN : Number(entered);
  const valid = Number.isFinite(value);
  const whole = valid ? Math.round(value) : 0;
  const matched = choices.chips.some((chip) => chip.value === whole);
  const move = (by: number) => setEntered(String(Math.min(choices.limit, Math.max(0, whole + by))));
  function close() {
    setOpen(false);
    setNotice(null);
    setEntered(String(choices.start));
  }
  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!valid || busy) return;
    setBusy(true);
    const outcome = await onSet(whole);
    if (!mounted.current) return;
    setBusy(false);
    if (outcome.ok) onDone();
    else setNotice(outcome.notice);
  }
  return (
    <div className="set-target">
      <button
        type="button"
        className="set-toggle"
        aria-expanded={open}
        aria-controls={body}
        disabled={!!blocked}
        onClick={() => {
          if (open) return close();
          // From what it is now: a poll since the panel opened may have changed it.
          setEntered(String(choices.start));
          setOpen(true);
        }}
      >
        {name}
        <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
          <path d="M4 6l4 4 4-4" />
        </svg>
      </button>
      {blocked ? <p className="set-note">{blocked}</p> : null}
      {open && !blocked ? (
        <form id={body} className="set-body" noValidate onSubmit={(event) => void submit(event)}>
          <div className="stepper">
            <button type="button" aria-label={`Lower by ${step}${unit}`} disabled={busy} onClick={() => move(-step)}>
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
                max={choices.limit}
                step="any"
                value={entered}
                aria-label={unit === "%" ? "Fan speed in percent" : "Temperature in degrees"}
                onChange={(event) => setEntered(event.target.value)}
              />
              <span aria-hidden="true">{unit === "%" ? "%" : "°C"}</span>
            </label>
            <button type="button" aria-label={`Raise by ${step}${unit}`} disabled={busy} onClick={() => move(step)}>
              <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
                <path d="M8 3.5v9M3.5 8h9" />
              </svg>
            </button>
          </div>
          <div className="chips">
            {choices.chips.map((chip) => (
              <button
                key={chip.label}
                type="button"
                aria-pressed={valid && chip.value === whole}
                disabled={busy}
                onClick={() => setEntered(String(chip.value))}
              >
                {chip.color ? <i style={{ background: chip.color }} aria-hidden="true" /> : null}
                {chip.label}
              </button>
            ))}
            {valid && !matched ? <span className="custom">Custom</span> : null}
          </div>
          <p className="set-note">{choices.note}</p>
          {notice ? <p role="alert">{notice}</p> : null}
          <div className="set-actions">
            <button type="button" onClick={close}>
              Cancel
            </button>
            <button type="submit" className="primary" disabled={!valid || busy}>
              {actionLabel(whole, reading, unit)}
            </button>
          </div>
        </form>
      ) : null}
    </div>
  );
}
