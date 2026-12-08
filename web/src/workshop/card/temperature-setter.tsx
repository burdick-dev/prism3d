import "./temperature-setter.css";
import { type CSSProperties, type FormEvent, type ReactNode, useEffect, useId, useRef, useState } from "react";
import type { Presets } from "../data/presets";
import type { Outcome } from "../data/requests";
import { usePlacement } from "./placement";

/**
 * Sets one heater's temperature (Figma frame 22) or one fan's speed (frame 23): Off, the
 * presets, or a custom whole number of degrees or percent. Choosing sends at once and closes on
 * success; a refusal stays and says why. Escape or pressing elsewhere closes it without sending.
 */
export function TemperatureSetter({
  title,
  reading,
  target,
  presets,
  details,
  onSet,
  onClose,
  unit = "°",
}: {
  title: string;
  reading: number;
  /** The heater's target; `null` or absent when the printer does not report one. */
  target: number | null | undefined;
  presets: Presets;
  /** The heater's details, for touch screens, where pressing the tile opened this instead. */
  details?: ReactNode;
  onSet: (target: number) => Promise<Outcome>;
  onClose: () => void;
  /** Degrees for a heater, percent for a fan, which also goes no higher than 100. */
  unit?: "°" | "%";
}) {
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const panel = useRef<HTMLElement>(null);
  const { shift, flipped, room } = usePlacement(true, panel, "below");
  const field = useId();
  /** What had focus when the setter opened: the heater's tile, which gets it back. */
  const [opener] = useState(() => (document.activeElement instanceof HTMLElement ? document.activeElement : null));
  /** False once the setter is gone, so a late answer cannot close a setter opened since. */
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);
  /** Closes and returns focus to the tile; an outside press keeps focus where it went instead. */
  const done = useRef(onClose);
  done.current = () => {
    onClose();
    opener?.focus();
  };
  useEffect(() => {
    // Without scrolling: this can run before the setter is placed, while it may still hang past
    // the window, and scrolling to it then would move its tile out from under it. Placed, it fits.
    panel.current?.querySelector("button")?.focus({ preventScroll: true });
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") done.current();
    };
    const elsewhere = (event: MouseEvent) => {
      if (event.target instanceof Node && !panel.current?.contains(event.target)) onClose();
    };
    document.addEventListener("keydown", closeOnEscape);
    document.addEventListener("mousedown", elsewhere);
    return () => {
      document.removeEventListener("keydown", closeOnEscape);
      document.removeEventListener("mousedown", elsewhere);
    };
  }, [onClose]);

  async function choose(value: number) {
    setBusy(true);
    const outcome = await onSet(value);
    if (!open.current) return;
    setBusy(false);
    if (outcome.ok) done.current();
    else setNotice(outcome.notice);
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const entered = String(new FormData(event.currentTarget).get("custom") ?? "").trim();
    const value = Number(entered);
    if (entered === "" || !Number.isFinite(value)) return;
    void choose(Math.round(value));
  }

  return (
    <section
      ref={panel}
      role="dialog"
      aria-label={title}
      className={flipped ? "setter above" : "setter"}
      style={{ "--shift": `${shift}px`, "--room": room === undefined ? undefined : `${room}px` } as CSSProperties}
    >
      <header>
        <h4>{title}</h4>
        <span>
          {Math.round(reading)}
          {unit}
          {target == null ? "" : ` → ${target ? `${Math.round(target)}${unit}` : "off"}`}
        </span>
      </header>
      <div className="choices">
        {[0, ...presets.values].map((value) => (
          <button key={value} type="button" disabled={busy} onClick={() => void choose(value)}>
            {value === 0 ? "Off" : `${value}${unit}`}
          </button>
        ))}
      </div>
      <form onSubmit={submit}>
        <label htmlFor={field} className="visually-hidden">
          {unit === "%" ? "Custom fan speed in percent" : "Custom temperature in degrees"}
        </label>
        <input
          id={field}
          type="number"
          inputMode="decimal"
          min={0}
          max={unit === "%" ? 100 : undefined}
          step="any"
          placeholder={`Custom ${unit}`}
          name="custom"
        />
        <button type="submit" disabled={busy}>
          Set
        </button>
      </form>
      {presets.source ? <p className="source">{presets.source}</p> : null}
      {notice ? <p role="alert">{notice}</p> : null}
      {details ? (
        <details>
          <summary>Details</summary>
          {details}
        </details>
      ) : null}
    </section>
  );
}

/** "Set nozzle temperature", "Set left nozzle temperature", "Set T2 temperature", "Set bed temperature". */
export function setterTitle(label: string) {
  if (label === "Nozzle") return "Set nozzle temperature";
  if (label === "Left" || label === "Right") return `Set ${label.toLowerCase()} nozzle temperature`;
  if (label === "Bed" || label === "Chamber") return `Set ${label.toLowerCase()} temperature`;
  return `Set ${label} temperature`;
}
