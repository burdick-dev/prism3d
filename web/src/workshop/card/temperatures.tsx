import { type CSSProperties, useCallback, useEffect, useRef, useState } from "react";
import { type Caption, clockAt, readingCaption } from "../data/card-text";
import { aboutHeater, type PrinterError } from "../data/errors";
import { idle as isIdle, type Printer } from "../data/printers";
import type { PrusaLink } from "../data/prusa-links";
import { enclosureReadings, type Reading, toolheadReadings } from "../data/readings";
import { type HeaterActions, HeaterPanel } from "./heater-panel";
import { CautionMark } from "./place-message";
import { SnapshotTile } from "./prusa-readings";
import { CardSection } from "./section";

/**
 * The temperature tiles. Pressing one opens its panel beside it (Figma, Temperature panel): the
 * reading, the heater's details, and Set temperature when Prism3D can set it. One panel is open
 * at a time. A heater a message is about shows it on its tile, whether or not a job is running
 * (Figma, Printer messages: Heater fault), and its panel says what is wrong.
 */
export function Temperatures({
  printer,
  actions = {},
  link,
}: {
  printer: Printer;
  actions?: HeaterActions;
  link?: PrusaLink | undefined;
}) {
  const extra = link?.extra;
  /** The tile whose panel is open, by label; its reading is looked up afresh on each poll. */
  const [opened, setOpened] = useState<string | null>(null);
  const close = useCallback(() => setOpened(null), []);
  const readings = [...toolheadReadings(printer), ...enclosureReadings(printer)];
  const count = readings.length + (extra?.missing.length ?? 0);
  if (count === 0) return null;
  const idle = isIdle(printer);
  const heated = (reading: Reading) => !!reading.heater && (printer.settable ?? []).includes(reading.heater);
  const message = (reading: Reading) => (reading.heater && printer.errors?.find(aboutHeater(reading.heater))) || null;
  return (
    <CardSection title="Temperatures">
      <div className="temps" style={{ "--tiles": Math.min(4, count) } as CSSProperties}>
        {readings.map((reading) => (
          <div key={reading.label} className="tile-anchor">
            <Tile
              reading={reading}
              linked={!!link}
              savedTarget={extra?.targets.get(reading.label)}
              heated={heated(reading)}
              message={message(reading)}
              open={opened === reading.label}
              onPress={() => setOpened(opened === reading.label ? null : reading.label)}
            />
            {opened === reading.label ? (
              <HeaterPanel
                key={reading.label}
                printer={printer}
                reading={reading}
                savedTarget={extra?.targets.get(reading.label)}
                message={message(reading)}
                idle={idle}
                actions={actions}
                onClose={close}
              />
            ) : null}
          </div>
        ))}
        {extra?.missing.map((reading) => (
          <SnapshotTile key={reading.label} reading={reading} />
        ))}
      </div>
    </CardSection>
  );
}

function Tile({
  reading,
  linked,
  savedTarget,
  heated,
  message,
  open,
  onPress,
}: {
  reading: Reading;
  linked: boolean;
  savedTarget?: number | undefined;
  /** Whether Prism3D can set this heater, so a missing target is unknown rather than absent. */
  heated: boolean;
  message: PrinterError | null;
  open: boolean;
  onPress: () => void;
}) {
  const caption = tileCaption(reading, heated, linked, savedTarget);
  const reached = useJustReached(liveCaption(caption, savedTarget));
  return (
    <button
      type="button"
      className={["tile", reading.active ? "active" : "", message ? `fault ${message.level}` : ""].join(" ").trim()}
      aria-haspopup="dialog"
      aria-expanded={open}
      onClick={onPress}
    >
      <span title={reading.label}>{reading.label}</span>
      {reading.active && reading.several ? <i className="active-dot" aria-hidden="true" /> : null}
      <strong>{Math.round(reading.value)}°</strong>
      {message ? (
        <small className="fault" title={message.title}>
          <CautionMark error={message} silent />
          {message.title}
        </small>
      ) : caption ? (
        <small className={reached ? "reached" : caption.tone} title={caption.text}>
          {reached ? `${caption.text} ✓` : caption.text}
        </small>
      ) : null}
    </button>
  );
}

function tileCaption(reading: Reading, heated: boolean, linked: boolean, savedTarget?: number) {
  const target = reading.target ?? savedTarget;
  if (linked && target == null && (reading.label === "Bed" || reading.label === "Nozzle")) {
    return { text: "target not reported" };
  }
  return readingCaption({ ...reading, target }, heated || target != null);
}

// A snapshot isn't evidence that the local heater just reached its target.
function liveCaption(caption: Caption | null, savedTarget?: number) {
  return savedTarget == null ? caption : null;
}

/**
 * Whether the reading reached its target within the last minute, as this card saw it happen
 * (Figma, Event workflows: Heater set, then at target). A heater already at its target when the
 * card first shows it gets no tick.
 */
function useJustReached(caption: Caption | null) {
  const moving = caption?.tone === "heat" || caption?.tone === "cool";
  const at = caption?.at === true;
  const was = useRef(moving);
  const [reached, setReached] = useState(false);
  useEffect(() => {
    if (was.current && at) setReached(true);
    if (!at) setReached(false);
    was.current = moving;
  }, [moving, at]);
  useEffect(() => {
    if (!reached) return;
    const timer = setTimeout(() => setReached(false), 60_000);
    return () => clearTimeout(timer);
  }, [reached]);
  return reached && at;
}

/**
 * An offline printer's tiles (Figma, Event workflows): a dash, never a stale number as if live, and
 * under it the last value and when Prism3D last heard from the printer. Nothing opens.
 */
export function LastTemperatures({ printer }: { printer: Printer }) {
  const readings = [...toolheadReadings(printer), ...enclosureReadings(printer)];
  return <LastReadings readings={readings} at={printer.offline_since} />;
}

export function LastReadings({ readings, at }: { readings: Reading[]; at?: number | null | undefined }) {
  if (readings.length === 0) return null;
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
