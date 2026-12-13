import { useState } from "react";
import { Banner, Button } from "../../ui";
import { noDetails } from "../data/details";
import { availableControls, type Control, idle, type Printer } from "../data/printers";
import type { PrinterPowerReading } from "../data/use-power-readings";
import "./controls.css";
import { type Home, type Jog, JogControl } from "./jog";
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
      {can.pause ? (
        <Button type="button" disabled={off} onClick={() => onControl("pause")}>
          Pause
        </Button>
      ) : null}
      {can.resume ? (
        <Button type="button" disabled={off} onClick={() => onControl("resume")}>
          Resume
        </Button>
      ) : null}
      {can.stop ? (
        <Button type="button" variant="secondary" className="stop" disabled={off} onClick={onStop}>
          Stop
        </Button>
      ) : null}
    </>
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
            <button
              type="button"
              role="switch"
              aria-checked={printer.light_on === true}
              aria-label={`Light on ${printer.name}`}
              className="card-switch"
              disabled={light.busy}
              onClick={() => light.onControl(printer.light_on ? "light_off" : "light_on")}
            >
              <span aria-hidden="true">Light</span>
              <i aria-hidden="true" />
            </button>
          ) : null}
        </fieldset>
      ) : null}
      {notice ? <Banner>{notice}</Banner> : null}
    </>
  );
}
