import "./fans.css";
import { useCallback, useState } from "react";
import type { AirDuct, Details, Fan } from "../data/details";
import { fanChoices } from "../data/presets";
import type { Outcome } from "../data/requests";
import { notices } from "../data/requests";
import { Panel, PanelValue } from "./panel";
import { CardSection } from "./section";
import { SetTarget } from "./set-target";

type SetFan = (fan: string, percent: number) => Promise<Outcome>;
type SetAirDuct = (mode: number) => Promise<Outcome>;

/**
 * The fan tiles (Figma frame 23). Pressing a fan the printer lets Prism3D set opens its panel,
 * printing or not, with Set speed; the firmware's own fans say "auto" and do not open. A printer
 * with an air duct shows its switch under them.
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
            <FanTile
              fan={fan}
              open={fan === open}
              onPress={onSetFan && fan.id ? () => setSetting(fan.id === setting ? null : (fan.id ?? null)) : undefined}
            />
            {open && onSetFan && fan === open ? (
              <Panel key={open.id} title={`${open.label} fan`} onClose={close}>
                {(done) => (
                  <>
                    <PanelValue value={open.percent} unit="%" />
                    <SetTarget
                      name="Set speed"
                      unit="%"
                      reading={open.percent}
                      choices={fanChoices(open.percent)}
                      onSet={(percent) => onSetFan(open.id as string, percent)}
                      onDone={done}
                    />
                  </>
                )}
              </Panel>
            ) : null}
          </div>
        ))}
      </div>
      {duct && onSetAirDuct ? <AirDuctControl duct={duct} idle={idle} onSet={onSetAirDuct} /> : null}
    </CardSection>
  );
}

function FanTile({ fan, open, onPress }: { fan: Fan; open: boolean; onPress?: () => void }) {
  const content = (
    <>
      <span title={fan.label}>{fan.label}</span>
      <strong>{Math.round(fan.percent)}%</strong>
      {fan.id ? null : <small>auto</small>}
    </>
  );
  if (onPress) {
    return (
      <button type="button" className="tile" aria-haspopup="dialog" aria-expanded={open} onClick={onPress}>
        {content}
      </button>
    );
  }
  return <p>{content}</p>;
}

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
function AirDuctControl({ duct, idle, onSet }: { duct: AirDuct; idle: boolean; onSet: SetAirDuct }) {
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
