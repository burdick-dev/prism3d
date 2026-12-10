import { type CSSProperties, useCallback, useState } from "react";
import { clockAt, readingCaption } from "../data/card-text";
import { enclosureReadings, idle as isIdle, type Printer, type Reading, toolheadReadings } from "../data/printers";
import { type HeaterActions, HeaterPanel } from "./heater-panel";
import { CardSection } from "./section";

/**
 * The temperature tiles. Pressing one opens its panel beside it (Figma, Temperature panel): the
 * reading, the heater's details, and Set temperature when Prism3D can set it. One panel is open
 * at a time.
 */
export function Temperatures({ printer, actions = {} }: { printer: Printer; actions?: HeaterActions }) {
  /** The tile whose panel is open, by label; its reading is looked up afresh on each poll. */
  const [opened, setOpened] = useState<string | null>(null);
  const close = useCallback(() => setOpened(null), []);
  const readings = [...toolheadReadings(printer), ...enclosureReadings(printer)];
  if (readings.length === 0) return null;
  const idle = isIdle(printer);
  const heated = (reading: Reading) => !!reading.heater && (printer.settable ?? []).includes(reading.heater);
  return (
    <CardSection title="Temperatures">
      <div className="temps" style={{ "--tiles": Math.min(4, readings.length) } as CSSProperties}>
        {readings.map((reading) => (
          <div key={reading.label} className="tile-anchor">
            <Tile
              reading={reading}
              heated={heated(reading)}
              open={opened === reading.label}
              onPress={() => setOpened(opened === reading.label ? null : reading.label)}
            />
            {opened === reading.label ? (
              <HeaterPanel
                key={reading.label}
                printer={printer}
                reading={reading}
                idle={idle}
                actions={actions}
                onClose={close}
              />
            ) : null}
          </div>
        ))}
      </div>
    </CardSection>
  );
}

function Tile({
  reading,
  heated,
  open,
  onPress,
}: {
  reading: Reading;
  /** Whether Prism3D can set this heater, so a missing target is unknown rather than absent. */
  heated: boolean;
  open: boolean;
  onPress: () => void;
}) {
  const caption = readingCaption(reading, heated || reading.target != null);
  return (
    <button
      type="button"
      className={reading.active ? "tile active" : "tile"}
      aria-haspopup="dialog"
      aria-expanded={open}
      onClick={onPress}
    >
      <span title={reading.label}>{reading.label}</span>
      {reading.active && reading.several ? <i className="active-dot" aria-hidden="true" /> : null}
      <strong>{Math.round(reading.value)}°</strong>
      {caption ? (
        <small className={caption.tone} title={caption.text}>
          {caption.text}
        </small>
      ) : null}
    </button>
  );
}

/**
 * An offline printer's tiles (Figma, Event workflows): a dash, never a stale number as if live, and
 * under it the last value and when Prism3D last heard from the printer. Nothing opens.
 */
export function LastTemperatures({ printer }: { printer: Printer }) {
  const readings = [...toolheadReadings(printer), ...enclosureReadings(printer)];
  if (readings.length === 0) return null;
  const at = printer.offline_since;
  return (
    <CardSection title="Temperatures">
      <div className="temps last" style={{ "--tiles": Math.min(4, readings.length) } as CSSProperties}>
        {readings.map((reading) => {
          const last = `${Math.round(reading.value)}°${at == null ? "" : ` at ${clockAt(at)}`}`;
          return (
            <div key={reading.label} className="tile-anchor">
              <p>
                <span title={reading.label}>{reading.label}</span>
                <strong>
                  <span aria-hidden="true">—</span>
                  <span className="visually-hidden">No reading</span>
                </strong>
                <small title={last}>{last}</small>
              </p>
            </div>
          );
        })}
      </div>
    </CardSection>
  );
}
