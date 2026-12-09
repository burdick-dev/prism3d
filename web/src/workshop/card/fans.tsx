import "./fans.css";
import { useCallback, useState } from "react";
import type { AirDuct, Details, Fan } from "../data/details";
import { fanSeries } from "../data/history";
import { fanChoices } from "../data/presets";
import type { Outcome } from "../data/requests";
import { notices } from "../data/requests";
import { PanelHistory, PanelMore } from "./history";
import { Panel, PanelValue } from "./panel";
import { CardSection } from "./section";
import { SetTarget } from "./set-target";

type SetFan = (fan: string, percent: number) => Promise<Outcome>;
type SetAirDuct = (mode: number) => Promise<Outcome>;

/**
 * The fan tiles (Figma frame 23). Pressing one opens its panel (Figma, History): the speed, its
 * graph, and folded under Details, the speed setter for a fan the printer lets Prism3D set,
 * printing or not.
 * The firmware's own fans say "auto". A printer with an air duct shows its switch under them.
 */
export function CardFans({
  printerId,
  details,
  idle,
  onSetFan,
  onSetAirDuct,
}: {
  printerId: string;
  details: Details;
  idle: boolean;
  onSetFan?: SetFan;
  onSetAirDuct?: SetAirDuct;
}) {
  /** The fan whose panel is open, by label; its speed is looked up afresh on each poll. */
  const [opened, setOpened] = useState<string | null>(null);
  const close = useCallback(() => setOpened(null), []);
  const duct = details.air_duct && onSetAirDuct ? details.air_duct : null;
  if (details.fans.length === 0 && !duct) return null;
  return (
    <CardSection title="Fans">
      <div className="temps fans">
        {details.fans.map((fan) => (
          <div key={fan.label + (fan.id ?? "")} className="tile-anchor">
            <FanTile
              fan={fan}
              open={opened === fan.label}
              onPress={() => setOpened(opened === fan.label ? null : fan.label)}
            />
            {opened === fan.label ? (
              <FanPanel
                key={fan.label}
                printerId={printerId}
                fan={fan}
                idle={idle}
                onSetFan={onSetFan}
                onClose={close}
              />
            ) : null}
          </div>
        ))}
      </div>
      {duct && onSetAirDuct ? <AirDuctControl duct={duct} idle={idle} onSet={onSetAirDuct} /> : null}
    </CardSection>
  );
}

function FanPanel({
  printerId,
  fan,
  idle,
  onSetFan,
  onClose,
}: {
  printerId: string;
  fan: Fan;
  idle: boolean;
  onSetFan?: SetFan;
  onClose: () => void;
}) {
  const id = fan.id;
  const title = `${fan.label} fan`;
  return (
    <Panel title={title} onClose={onClose}>
      {(done) => (
        <>
          <PanelValue value={fan.percent} unit="%" reading={{ target: null, caption: fanCaption(fan, idle) }} />
          <PanelHistory printerId={printerId} series={fanSeries(fan.label)} name={title} unit="%" />
          {id && onSetFan ? (
            <PanelMore title="Details">
              <SetTarget
                name="Set speed"
                unit="%"
                reading={fan.percent}
                choices={fanChoices(fan.percent)}
                folded
                onSet={(percent) => onSetFan(id, percent)}
                onDone={done}
              />
            </PanelMore>
          ) : null}
        </>
      )}
    </Panel>
  );
}

/**
 * "Auto" on a fan the firmware runs, as its tile says; "Auto · set by the print" on one the print
 * is running (Figma, History); nothing on an idle printer's fan, which stays where it was set.
 */
function fanCaption(fan: Fan, idle: boolean) {
  if (!fan.id) return "Auto";
  return idle ? null : "Auto · set by the print";
}

function FanTile({ fan, open, onPress }: { fan: Fan; open: boolean; onPress: () => void }) {
  return (
    <button type="button" className="tile" aria-haspopup="dialog" aria-expanded={open} onClick={onPress}>
      <span title={fan.label}>{fan.label}</span>
      <strong>{Math.round(fan.percent)}%</strong>
      {fan.id ? null : <small>auto</small>}
    </button>
  );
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
