import { useState } from "react";
import type { AirDuct } from "../data/details";
import { notices, type Outcome } from "../data/requests";

export type SetAirDuct = (mode: number) => Promise<Outcome>;

/** Each air duct mode's name, and its short name on a compact card. */
const modes: Record<number, { name: string; short: string }> = {
  0: { name: "Cooling", short: "Cool" },
  1: { name: "Heating", short: "Heat" },
};

/**
 * "Air duct", then a switch of its modes, each with its dot: cool or heat. Choosing one while the
 * printer is idle switches the duct; while it prints, the switch says why it cannot. A refusal
 * shows under it. A compact card shows the chosen mode's short name and the others' dots.
 */
export function AirDuctSwitch({ duct, idle, onSet }: { duct: AirDuct; idle: boolean; onSet: SetAirDuct }) {
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  async function choose(mode: number) {
    if (mode === duct.mode) return;
    if (!idle) return setNotice(notices.airDuctIdleOnly);
    setNotice(null);
    setBusy(true);
    const outcome = await onSet(mode);
    setBusy(false);
    setNotice(outcome.ok ? null : outcome.notice);
  }
  return (
    <div className="air-duct">
      <div className="air-duct-switch">
        <span className="air-duct-label" aria-hidden="true">
          Air duct
        </span>
        {duct.modes.map((mode) => (
          <button
            key={mode}
            type="button"
            className={mode === 0 ? "cool" : "heat"}
            aria-pressed={mode === duct.mode}
            aria-label={`Air duct: ${modes[mode]?.name ?? `mode ${mode}`}`}
            disabled={busy}
            onClick={() => void choose(mode)}
          >
            <i aria-hidden="true" />
            <span className="long">{modes[mode]?.name ?? `Mode ${mode}`}</span>
            <span className="short">{modes[mode]?.short ?? mode}</span>
          </button>
        ))}
      </div>
      {notice ? <p role="alert">{notice}</p> : null}
    </div>
  );
}
