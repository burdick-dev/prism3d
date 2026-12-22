import "./fans.css";
import { useCallback, useState } from "react";
import type { Details, Fan } from "../data/details";
import { fanSeries } from "../data/history";
import { fanChoices } from "../data/presets";
import type { Outcome } from "../data/requests";
import { AirDuctSwitch, type SetAirDuct } from "./air-duct-switch";
import { MonitoringDetail } from "./control-access";
import { PanelHistory, PanelMore } from "./history";
import { Panel, PanelValue } from "./panel";
import { CardSection } from "./section";
import { SetTarget } from "./set-target";

type SetFan = (fan: string, percent: number) => Promise<Outcome>;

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
  monitoring = false,
  onEdit,
}: {
  printerId: string;
  details: Details;
  idle: boolean;
  onSetFan?: SetFan | undefined;
  onSetAirDuct?: SetAirDuct | undefined;
  monitoring?: boolean;
  onEdit?: (() => void) | undefined;
}) {
  /** The fan whose panel is open, by label; its speed is looked up afresh on each poll. */
  const [opened, setOpened] = useState<string | null>(null);
  const close = useCallback(() => setOpened(null), []);
  const duct = onSetAirDuct || monitoring ? details.air_duct : null;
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
                monitoring={monitoring}
                onEdit={onEdit}
                onClose={close}
              />
            ) : null}
          </div>
        ))}
      </div>
      {duct ? <AirDuctSwitch duct={duct} idle={idle} onSet={onSetAirDuct} /> : null}
    </CardSection>
  );
}

function FanPanel({
  printerId,
  fan,
  idle,
  onSetFan,
  monitoring,
  onEdit,
  onClose,
}: {
  printerId: string;
  fan: Fan;
  idle: boolean;
  onSetFan?: SetFan | undefined;
  monitoring: boolean;
  onEdit?: (() => void) | undefined;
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
          {monitoring ? (
            <MonitoringDetail
              detail="Fan speed can’t be set from Prism3D while this printer is monitoring only."
              onEdit={onEdit}
            />
          ) : null}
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
