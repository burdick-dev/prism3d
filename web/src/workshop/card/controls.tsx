import { useState } from "react";
import { Banner, Button } from "../../ui";
import { noDetails } from "../data/details";
import { availableControls, type Control, idle, type Printer } from "../data/printers";
import type { PrinterPowerReading } from "../data/use-power-readings";
import "./controls.css";
import { IconAction } from "./icon-action";
import { type Home, type Jog, JogControl } from "./jog";
import { LightAction } from "./light-action";
import { CardPower } from "./plug-control";

export type CardControlActions = {
  busy: boolean;
  onControl: (control: Control) => void;
  onStop: () => void;
  onJog?: Jog;
  onHome?: Home;
};

/** Job actions on the left, live device readings and toggles on the right. */
export function CardControls({
  printer,
  actions,
  powerReading,
  refreshPower,
}: {
  printer: Printer;
  actions?: CardControlActions;
  powerReading?: PrinterPowerReading;
  refreshPower?: () => void;
}) {
  const can = availableControls(printer);
  return (
    <div className="actions card-controls">
      {actions ? <JobControls printer={printer} can={can} actions={actions} /> : null}
      <DeviceControls
        printer={printer}
        light={can.light ? actions : undefined}
        powerReading={powerReading}
        refreshPower={actions && refreshPower}
      />
    </div>
  );
}

function JobControls({
  printer,
  can,
  actions,
}: {
  printer: Printer;
  can: ReturnType<typeof availableControls>;
  actions: CardControlActions;
}) {
  const { busy, onControl, onStop, onJog, onHome } = actions;
  const motion = (printer.details ?? noDetails).motion;
  const off = busy || !can.online;
  const move = can.online && idle(printer) && motion && onJog && onHome ? { motion, onJog, onHome } : null;
  return (
    <>
      {move ? <JogControl motion={move.motion} onJog={move.onJog} onHome={move.onHome} /> : null}
      {can.pause || can.resume || can.stop ? (
        <div className="card-job-actions">
          {can.pause ? <TransportAction action="Pause" disabled={off} run={() => onControl("pause")} /> : null}
          {can.resume ? <TransportAction action="Resume" disabled={off} run={() => onControl("resume")} /> : null}
          {can.stop ? (
            <Button type="button" variant="secondary" className="stop" disabled={off} onClick={onStop}>
              <TransportIcon action="Stop" />
              Stop
            </Button>
          ) : null}
        </div>
      ) : null}
    </>
  );
}

function TransportAction({
  action,
  disabled,
  run,
}: {
  action: "Pause" | "Resume";
  disabled: boolean;
  run: () => void;
}) {
  return (
    <IconAction
      className="card-icon-button"
      aria-label={action}
      hint={`${action} print`}
      disabled={disabled}
      onClick={run}
    >
      <TransportIcon action={action} />
    </IconAction>
  );
}

const paths = {
  Pause: "M4.5 3h2.7v12H4.5zm6.3 0h2.7v12h-2.7z",
  Resume: "M5.5 2.6v12.8L15 9z",
  Stop: "M3.5 3.5h11v11h-11z",
};

function TransportIcon({ action }: { action: keyof typeof paths }) {
  const size = action === "Stop" ? 18 : 22;
  return (
    <svg aria-hidden="true" width={size} height={size} viewBox="0 0 18 18">
      <path d={paths[action]} fill="currentColor" />
    </svg>
  );
}

function DeviceControls({
  printer,
  light,
  powerReading,
  refreshPower,
}: {
  printer: Printer;
  light?: CardControlActions;
  powerReading?: PrinterPowerReading;
  refreshPower?: () => void;
}) {
  const [notice, setNotice] = useState<string | null>(null);
  const showPower = powerReading?.power || powerReading?.plug_state ? powerReading : undefined;
  return (
    <>
      {light || showPower ? (
        <fieldset className="card-device-controls" aria-label="Device controls">
          {showPower ? (
            <CardPower printer={printer} reading={showPower} refresh={refreshPower} onNotice={setNotice} />
          ) : null}
          {light ? (
            <LightAction
              on={printer.light_on === true}
              name={`Light on ${printer.name}`}
              disabled={light.busy}
              onToggle={() => light.onControl(printer.light_on ? "light_off" : "light_on")}
            />
          ) : null}
        </fieldset>
      ) : null}
      {notice ? <Banner>{notice}</Banner> : null}
    </>
  );
}
