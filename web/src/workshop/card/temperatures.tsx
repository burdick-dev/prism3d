import { type CSSProperties, type ReactNode, useCallback, useState } from "react";
import { readingCaption } from "../data/card-text";
import { describes, tileStatus } from "../data/nozzle";
import { presets } from "../data/presets";
import { enclosureReadings, idle as isIdle, type Printer, type Reading, toolheadReadings } from "../data/printers";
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
  const idle = isIdle(printer);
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
    heated: (reading: Reading) => !!reading.heater && (printer.settable ?? []).includes(reading.heater),
    onPress: (reading: Reading) => setSetting(reading.heater ?? null),
    open: setter ? setting : null,
    setter,
  };
  return (
    <CardSection title="Temperatures">
      <Tiles readings={[...toolheads, ...enclosure]} {...tiles} />
    </CardSection>
  );
}

function Tiles({
  readings,
  idle,
  settable,
  heated,
  onPress,
  open,
  setter,
}: {
  readings: Reading[];
  idle: boolean;
  settable: (reading: Reading) => boolean;
  /** Whether a reading has a heater Prism3D can set, so a missing target is unknown, not absent. */
  heated: (reading: Reading) => boolean;
  onPress: (reading: Reading) => void;
  /** The heater whose setter is open, which opens beside its own tile. */
  open: string | null;
  setter: ReactNode;
}) {
  return (
    <div className="temps" style={{ "--tiles": Math.min(4, readings.length) } as CSSProperties}>
      {readings.map((reading) => (
        <div key={reading.label} className="tile-anchor">
          <Tile reading={reading} idle={idle} settable={settable(reading)} heated={heated(reading)} onPress={onPress} />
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
  heated,
  onPress,
}: {
  reading: Reading;
  idle: boolean;
  settable: boolean;
  heated: boolean;
  onPress: (reading: Reading) => void;
}) {
  const caption = readingCaption(reading, heated || reading.target != null);
  const content = (
    <>
      <span title={reading.label}>{reading.label}</span>
      {reading.active && reading.several ? <i className="active-dot" aria-hidden="true" /> : null}
      <strong>{Math.round(reading.value)}°</strong>
      {caption ? (
        <small className={caption.tone} title={caption.text}>
          {caption.text}
        </small>
      ) : null}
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
