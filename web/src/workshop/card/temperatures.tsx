import { type ReactNode, useCallback, useState } from "react";
import { describes, tileStatus } from "../data/nozzle";
import { presets } from "../data/presets";
import { enclosureReadings, type Printer, type Reading, reach, toolheadReadings } from "../data/printers";
import { notices, type Outcome } from "../data/requests";
import { NozzleFacts, NozzleWithDetails } from "./nozzle-details";
import { CardSection } from "./section";
import { setterTitle, TemperatureSetter } from "./temperature-setter";

type SetTemperature = (heater: string, target: number) => Promise<Outcome>;

/**
 * The temperature tiles. Hovering a nozzle shows its details; pressing a heater the printer lets
 * Prism3D set opens its setter, while the printer is idle.
 */
export function Temperatures({ printer, onSetTemperature }: { printer: Printer; onSetTemperature?: SetTemperature }) {
  /** The heater whose setter is open; its reading is looked up afresh on each poll. */
  const [setting, setSetting] = useState<string | null>(null);
  const close = useCallback(() => setSetting(null), []);
  const toolheads = toolheadReadings(printer);
  const enclosure = enclosureReadings(printer);
  if (toolheads.length === 0 && enclosure.length === 0) return null;
  const state = reach(printer);
  // An unknown job state is not idle: the service would refuse.
  const idle = printer.job_state != null && state !== "printing" && state !== "paused";
  const open = [...toolheads, ...enclosure].find((reading) => reading.heater === setting);
  const settable = (reading: Reading) =>
    !!onSetTemperature && !!reading.heater && (printer.settable ?? []).includes(reading.heater);
  const setter =
    open?.heater && onSetTemperature && idle ? (
      <TemperatureSetter
        key={open.heater}
        title={setterTitle(open.label)}
        reading={open.value}
        target={open.target}
        presets={presets(printer, open.heater)}
        details={describes(open.nozzle) ? <NozzleFacts nozzle={open.nozzle} /> : undefined}
        onSet={(target) => onSetTemperature(open.heater as string, target)}
        onClose={close}
      />
    ) : null;
  const tiles = {
    idle,
    settable,
    onPress: (reading: Reading) => setSetting(reading.heater ?? null),
    open: setter ? setting : null,
    setter,
  };
  return (
    <CardSection title="Temperatures">
      {toolheads.length ? <Tiles readings={toolheads} className="toolheads" {...tiles} /> : null}
      {enclosure.length ? <Tiles readings={enclosure} className="enclosure" {...tiles} /> : null}
    </CardSection>
  );
}

function Tiles({
  readings,
  className,
  idle,
  settable,
  onPress,
  open,
  setter,
}: {
  readings: Reading[];
  className: string;
  idle: boolean;
  settable: (reading: Reading) => boolean;
  onPress: (reading: Reading) => void;
  /** The heater whose setter is open, which opens beside its own tile. */
  open: string | null;
  setter: ReactNode;
}) {
  return (
    <div className={`temps ${className}`}>
      {readings.map((reading) => (
        <div key={reading.label} className="tile-anchor">
          <Tile reading={reading} idle={idle} settable={settable(reading)} onPress={onPress} />
          {reading.heater === open ? setter : null}
        </div>
      ))}
    </div>
  );
}

function Tile({
  reading,
  idle,
  settable,
  onPress,
}: {
  reading: Reading;
  idle: boolean;
  settable: boolean;
  onPress: (reading: Reading) => void;
}) {
  const content = (
    <>
      <span>{reading.label}</span>
      {reading.active ? <em>Active</em> : null}
      <strong>{Math.round(reading.value)}°</strong>
      {reading.target ? <small>→ {Math.round(reading.target)}°</small> : null}
    </>
  );
  const press = settable && idle ? () => onPress(reading) : undefined;
  const className = reading.active ? "tile active" : "tile";
  if (describes(reading.nozzle)) {
    return (
      <NozzleWithDetails
        title={reading.label}
        status={tileStatus(reading.active, reading.several, reading.activeKnown)}
        nozzle={reading.nozzle}
        className={className}
        hint={settable && !idle ? notices.idleOnly : undefined}
        onPress={press}
      >
        {content}
      </NozzleWithDetails>
    );
  }
  if (press) {
    return (
      <button type="button" className={className} onClick={press}>
        {content}
      </button>
    );
  }
  return <p className={reading.active ? "active" : undefined}>{content}</p>;
}
