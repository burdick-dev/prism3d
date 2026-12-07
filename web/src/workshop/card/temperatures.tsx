import { useCallback, useState } from "react";
import { describes, tileStatus } from "../data/nozzle";
import { presets } from "../data/presets";
import { enclosureReadings, type Printer, type Reading, reach, toolheadReadings } from "../data/printers";
import { notices, type Outcome } from "../data/requests";
import { NozzleWithDetails } from "./nozzle-details";
import { CardSection } from "./section";
import { setterTitle, TemperatureSetter } from "./temperature-setter";

type SetTemperature = (heater: string, target: number) => Promise<Outcome>;

/**
 * The temperature tiles. Hovering a nozzle shows its details; pressing a heater the printer lets
 * Prism3D set opens its setter, while the printer is idle.
 */
export function Temperatures({ printer, onSetTemperature }: { printer: Printer; onSetTemperature?: SetTemperature }) {
  const [setting, setSetting] = useState<Reading | null>(null);
  const close = useCallback(() => setSetting(null), []);
  const toolheads = toolheadReadings(printer);
  const enclosure = enclosureReadings(printer);
  if (toolheads.length === 0 && enclosure.length === 0) return null;
  const state = reach(printer);
  const idle = state !== "printing" && state !== "paused";
  const settable = (reading: Reading) =>
    !!onSetTemperature && !!reading.heater && (printer.settable ?? []).includes(reading.heater);
  const tiles = { idle, settable, onPress: setSetting };
  return (
    <CardSection title="Temperatures">
      <div className="temperatures">
        {toolheads.length ? <Tiles readings={toolheads} className="toolheads" {...tiles} /> : null}
        {enclosure.length ? <Tiles readings={enclosure} className="enclosure" {...tiles} /> : null}
        {setting && onSetTemperature ? (
          <TemperatureSetter
            title={setterTitle(setting.label)}
            reading={setting.value}
            target={setting.target}
            presets={presets(printer, setting.heater as string)}
            onSet={(target) => onSetTemperature(setting.heater as string, target)}
            onClose={close}
          />
        ) : null}
      </div>
    </CardSection>
  );
}

function Tiles({
  readings,
  className,
  idle,
  settable,
  onPress,
}: {
  readings: Reading[];
  className: string;
  idle: boolean;
  settable: (reading: Reading) => boolean;
  onPress: (reading: Reading) => void;
}) {
  return (
    <div className={`temps ${className}`}>
      {readings.map((reading) => (
        <Tile key={reading.label} reading={reading} idle={idle} settable={settable(reading)} onPress={onPress} />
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
