import "./fans.css";
import { type CSSProperties, type FocusEvent, type KeyboardEvent, useCallback, useRef, useState } from "react";
import type { AirDuct, Details, Fan } from "../data/details";
import type { Outcome } from "../data/requests";
import { notices } from "../data/requests";
import { usePlacement } from "./placement";
import { CardSection } from "./section";
import { TemperatureSetter } from "./temperature-setter";

type SetFan = (fan: string, percent: number) => Promise<Outcome>;
type SetAirDuct = (mode: number) => Promise<Outcome>;

/** The presets a fan's setter offers besides Off; the slicer may change any of them. */
const fanPresets = {
  values: [50, 75, 100],
  source: "The slicer may change this again at the next layer.",
};

/**
 * The fan tiles (Figma frame 23). Pressing a fan the printer lets Prism3D set opens its setter,
 * printing or not; the firmware's own fans are shown faded and do not open. A printer with an
 * air duct shows its mode beside them.
 */
export function CardFans({
  details,
  idle,
  onSetFan,
  onSetAirDuct,
}: {
  details: Details;
  idle: boolean;
  onSetFan?: SetFan;
  onSetAirDuct?: SetAirDuct;
}) {
  const [setting, setSetting] = useState<string | null>(null);
  const close = useCallback(() => setSetting(null), []);
  const duct = details.air_duct && onSetAirDuct ? details.air_duct : null;
  if (details.fans.length === 0 && !duct) return null;
  const open = details.fans.find((fan) => fan.id != null && fan.id === setting);
  return (
    <CardSection title="Fans">
      <div className="temps fans">
        {details.fans.map((fan) => (
          <div key={fan.label + (fan.id ?? "")} className="tile-anchor">
            <FanTile fan={fan} onPress={onSetFan && fan.id ? () => setSetting(fan.id ?? null) : undefined} />
            {open && onSetFan && fan === open ? (
              <TemperatureSetter
                key={open.id}
                title={`Set ${open.label.toLowerCase()} fan speed`}
                reading={open.percent}
                target={null}
                presets={fanPresets}
                unit="%"
                onSet={(percent) => onSetFan(open.id as string, percent)}
                onClose={close}
              />
            ) : null}
          </div>
        ))}
        {duct && onSetAirDuct ? <AirDuctControl duct={duct} idle={idle} onSet={onSetAirDuct} /> : null}
      </div>
    </CardSection>
  );
}

function FanTile({ fan, onPress }: { fan: Fan; onPress?: () => void }) {
  const content = (
    <>
      <span title={fan.label}>{fan.label}</span>
      <strong>{Math.round(fan.percent)}%</strong>
    </>
  );
  if (onPress) {
    return (
      <button type="button" className="tile" onClick={onPress}>
        {content}
      </button>
    );
  }
  return <p className={fan.id ? undefined : "firmware"}>{content}</p>;
}

/** What each air duct mode does, as the menu says it. */
const modes: Record<number, { name: string; does: string }> = {
  0: { name: "Cooling", does: "Fans draw cool air through the chamber" },
  1: { name: "Heating", does: "Fans keep the chamber warm" },
};

const modeName = (mode: number) => modes[mode]?.name ?? "Other";

/**
 * "Air duct: Cooling", which opens a menu of the duct's modes while the printer is idle. Escape
 * or moving focus away closes it; a refusal shows under it.
 */
function AirDuctControl({ duct, idle, onSet }: { duct: AirDuct; idle: boolean; onSet: SetAirDuct }) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const { shift, flipped, room } = usePlacement(open, panel, "below");
  function close() {
    setOpen(false);
    trigger.current?.focus();
  }
  function leave(event: FocusEvent<HTMLDivElement>) {
    if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setOpen(false);
  }
  function onKey(event: KeyboardEvent) {
    if (event.key === "Escape" && open) {
      event.stopPropagation();
      close();
    }
  }
  async function choose(mode: number) {
    close();
    if (mode === duct.mode) return;
    setBusy(true);
    const outcome = await onSet(mode);
    setBusy(false);
    setNotice(outcome.ok ? null : outcome.notice);
  }
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: blur and Escape are handled once for the trigger and its menu.
    <div className="air-duct" onBlur={leave} onKeyDown={onKey}>
      <button
        ref={trigger}
        type="button"
        aria-expanded={open}
        disabled={busy}
        onClick={() => {
          setNotice(null);
          setOpen(!open);
        }}
      >
        Air duct: {modeName(duct.mode)}
      </button>
      {open ? (
        <div
          ref={panel}
          className={flipped ? "air-duct-panel above" : "air-duct-panel"}
          style={{ "--shift": `${shift}px`, "--room": room === undefined ? undefined : `${room}px` } as CSSProperties}
        >
          {idle ? (
            <ul aria-label="Air duct mode">
              {duct.modes.map((mode) => (
                <li key={mode}>
                  <button type="button" aria-pressed={mode === duct.mode} onClick={() => void choose(mode)}>
                    <strong>{modeName(mode)}</strong>
                    {modes[mode] ? <span>{modes[mode].does}</span> : null}
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            <p className="air-duct-note">{notices.airDuctIdleOnly}</p>
          )}
        </div>
      ) : null}
      {notice ? <p role="alert">{notice}</p> : null}
    </div>
  );
}
