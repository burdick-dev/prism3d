import "./temperature-setter.css";
import { type FormEvent, useEffect, useId, useRef, useState } from "react";
import type { Presets } from "../data/presets";
import type { Outcome } from "../data/requests";

/**
 * Sets one heater's temperature (Figma frame 22): Off, the presets, or a custom whole number of
 * degrees. Choosing sends at once and closes on success; a refusal stays and says why. Escape or
 * pressing elsewhere closes it without sending.
 */
export function TemperatureSetter({
  title,
  reading,
  target,
  presets,
  onSet,
  onClose,
}: {
  title: string;
  reading: number;
  target: number | null | undefined;
  presets: Presets;
  onSet: (target: number) => Promise<Outcome>;
  onClose: () => void;
}) {
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const panel = useRef<HTMLElement>(null);
  const field = useId();
  useEffect(() => {
    panel.current?.querySelector("button")?.focus();
    const closeOnEscape = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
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
    setBusy(false);
    if (outcome.ok) onClose();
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
    <section ref={panel} role="dialog" aria-label={title} className="setter">
      <header>
        <h4>{title}</h4>
        <span>
          {Math.round(reading)}° → {target ? `${Math.round(target)}°` : "off"}
        </span>
      </header>
      <div className="choices">
        {[0, ...presets.values].map((value) => (
          <button key={value} type="button" disabled={busy} onClick={() => void choose(value)}>
            {value === 0 ? "Off" : `${value}°`}
          </button>
        ))}
      </div>
      <form onSubmit={submit}>
        <label htmlFor={field} className="visually-hidden">
          Custom temperature in degrees
        </label>
        <input id={field} type="number" inputMode="decimal" min={0} step="any" placeholder="Custom °" name="custom" />
        <button type="submit" disabled={busy}>
          Set
        </button>
      </form>
      {presets.source ? <p className="source">{presets.source}</p> : null}
      {notice ? <p role="alert">{notice}</p> : null}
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
