import "./air-duct-toggle.css";
import { useEffect, useRef, useState } from "react";
import type { AirDuct } from "../data/details";
import { notices } from "../data/requests";
import type { SetAirDuct } from "./air-duct-switch";

/** The two modes the toggle flips between: Exhaust (mode 0) cools, Recirculate (mode 1) heats. */
const modes = [
  { mode: 0, name: "Exhaust", tone: "cool", detail: "Cooling: venting chamber air out", Icon: ExhaustIcon },
  { mode: 1, name: "Recirculate", tone: "heat", detail: "Heating: keeping warm air in", Icon: RecirculateIcon },
] as const;

/**
 * The air duct as one switch in the chamber's panel (Figma, Air duct toggle): the knob carries
 * the mode's icon and the track its thermal color, so the mode reads without the label. A tap
 * flips it while the printer is idle; while the printer confirms, the knob shows a spinner ring.
 * While it prints, a tap says why it cannot. A refusal shows under it.
 */
export function AirDuctToggle({ duct, idle, onSet }: { duct: AirDuct; idle: boolean; onSet?: SetAirDuct | undefined }) {
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const mounted = useRef(true);
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
    };
  }, []);
  // A mode the printer reports that is neither is shown by its number, not as Exhaust.
  const { name, tone, detail, Icon } = modes.find((each) => each.mode === duct.mode) ?? {
    name: `Mode ${duct.mode}`,
    tone: "unknown",
    detail: null,
    Icon: null,
  };
  const change = availableChange(duct, onSet);
  async function flip() {
    if (!change || busy) return;
    if (!idle) return setNotice(notices.airDuctIdleOnly);
    setNotice(null);
    setBusy(true);
    const outcome = await change.send();
    if (!mounted.current) return;
    setBusy(false);
    setNotice(outcome.ok ? null : outcome.notice);
  }
  return (
    <div className="duct-toggle">
      <div className="duct-row">
        <button
          type="button"
          className={`duct-switch ${tone}`}
          aria-label={`Air duct: ${name}`}
          title={change?.hint}
          aria-busy={busy}
          disabled={!change}
          onClick={() => void flip()}
        >
          <span className={busy ? "knob busy" : "knob"}>{Icon ? <Icon /> : null}</span>
        </button>
        <p>
          <strong>Air duct · {name}</strong>
          {detail ? <small>{detail}</small> : null}
        </p>
      </div>
      {notice ? <p role="alert">{notice}</p> : null}
    </div>
  );
}

/** No control without both permission to write and an alternative the printer supports. */
function availableChange(duct: AirDuct, onSet?: SetAirDuct) {
  if (!onSet) return;
  const next = modes.find((each) => each.mode !== duct.mode && duct.modes.includes(each.mode));
  if (!next) return;
  return { hint: `Switch to ${next.name}`, send: () => onSet(next.mode) };
}

function ExhaustIcon() {
  return (
    <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
      <path d="M8.5 3H3V13H8.5" />
      <path d="M6.5 8H14M11.5 10.5L14 8L11.5 5.5" />
    </svg>
  );
}

function RecirculateIcon() {
  return (
    <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true">
      <path d="M12.2 9.5A4.5 4.5 0 1 1 11 4.6" />
      <path d="M11.5 2V5H8.5" />
    </svg>
  );
}
