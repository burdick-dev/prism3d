import { useState } from "react";
import { useAccess } from "../../access";
import { Banner, Button } from "../../ui";
import { availableControls, type Control, type Printer } from "../data/printers";
import { noticeName, notices } from "../data/requests";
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
  onJog?: Jog | undefined;
  onHome?: Home | undefined;
};

/** Job actions on the left, live device readings and toggles on the right. */
export function CardControls({
  printer,
  actions,
  powerReading,
  refreshPower,
}: {
  printer: Printer;
  actions?: CardControlActions | undefined;
  powerReading?: PrinterPowerReading | undefined;
  refreshPower?: (() => void) | undefined;
}) {
  const can = availableControls(printer);
  const admin = useAccess().role === "admin";
  return (
    <>
      <div className="actions card-controls">
        {actions ? <JobControls can={can} actions={actions} /> : null}
        <DeviceControls
          printer={printer}
          light={can.light ? actions : undefined}
          monitoring={can.monitoring}
          powerReading={powerReading}
          refreshPower={admin && actions ? refreshPower : undefined}
        />
      </div>
      {actions && can.monitoring ? <p className="control-access-note">{notices.monitoringOnly}</p> : null}
    </>
  );
}

const transportLabels = { pause: "Pause", resume: "Resume" } as const;

function JobControls({ can, actions }: { can: ReturnType<typeof availableControls>; actions: CardControlActions }) {
  const { onJog, onHome } = actions;
  // A job that can be stopped gets exactly one transport action, even when it is offline.
  if (can.stop) {
    const control = can.pause ? "pause" : "resume";
    return <TransportControls control={control} actions={can.online && !can.monitoring ? actions : undefined} />;
  }

  const { motion } = can;
  if (!motion || !onJog || !onHome) return null;
  return <JogControl motion={motion} onJog={onJog} onHome={onHome} disabled={can.monitoring} />;
}

/** No handlers are passed to the read-only fallback card. */
export function TransportControls({
  control,
  actions,
}: {
  control: "pause" | "resume";
  actions?: CardControlActions | undefined;
}) {
  const label = transportLabels[control];
  const disabled = !actions || actions.busy;
  return (
    <div className="card-job-actions">
      <IconAction
        key={control}
        className="card-icon-button"
        aria-label={label}
        hint={`${label} print`}
        disabled={disabled}
        onClick={() => actions?.onControl(control)}
      >
        <TransportIcon action={label} />
      </IconAction>
      <Button type="button" variant="secondary" className="stop" disabled={disabled} onClick={actions?.onStop}>
        <TransportIcon action="Stop" />
        Stop
      </Button>
    </div>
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
  monitoring,
  powerReading,
  refreshPower,
}: {
  printer: Printer;
  light?: CardControlActions | undefined;
  monitoring: boolean;
  powerReading?: PrinterPowerReading | undefined;
  refreshPower?: (() => void) | undefined;
}) {
  const [notice, setNotice] = useState<string | null>(null);
  const power =
    powerReading?.power || powerReading?.plug_state ? (
      <CardPower printer={printer} reading={powerReading} refresh={refreshPower} onNotice={setNotice} />
    ) : null;
  const on = printer.light_on === true;
  const bulb = light ? (
    <LightAction
      on={on}
      name={`Light on ${printer.name}`}
      disabled={light.busy || monitoring}
      onToggle={() => light.onControl(on ? "light_off" : "light_on")}
    />
  ) : null;
  return (
    <>
      {power || bulb ? (
        <fieldset className="card-device-controls" aria-label="Device controls">
          {power}
          {bulb}
        </fieldset>
      ) : null}
      {notice ? <Banner code={noticeName(notice)}>{notice}</Banner> : null}
    </>
  );
}
