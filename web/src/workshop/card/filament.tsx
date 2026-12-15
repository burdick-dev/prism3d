import "./detail.css";
import { useCallback, useEffect, useState } from "react";
import type { Unit } from "../data/details";
import { aboutSlot, aboutUnit, type PrinterError } from "../data/errors";
import { type Slot, slotLabel } from "../data/printers";
import { type SlotAnswer, type SlotUnit, useSlotSpool } from "../data/slot-spool";
import { SlotWithDetails } from "./filament-details";
import { CautionMark, PlaceMessage } from "./place-message";
import { CardSection } from "./section";

/**
 * The loaded filament. A printer with units, such as Bambu AMS units, shows each unit with its
 * humidity and temperature, then any external spools; one without shows its slots as they are.
 * The slot a runout names shows Empty with the paused dot until the error clears. A slot or unit a
 * message is about gets a caution mark (Figma, Printer messages): a slot's details say what is
 * wrong, and a unit, which has no details to open, shows the message under its header.
 */
export function CardFilament({
  printerId,
  slots,
  units,
  ranOut,
  messages = [],
}: {
  printerId: string;
  slots: Slot[];
  units: Unit[];
  ranOut?: Slot | null;
  messages?: PrinterError[];
}) {
  if (slots.length === 0) return null;
  const external = slots.filter((slot) => slot.external);
  const loose = slots.filter((slot) => !slot.external && slot.unit == null);
  return (
    <CardSection title="Filament">
      {loose.length ? <Slots printerId={printerId} slots={loose} ranOut={ranOut} messages={messages} /> : null}
      {units.map((unit, place) => (
        <FilamentUnit
          key={unit.name}
          printerId={printerId}
          name={unit.name}
          unit={unit}
          slots={slots.filter((slot) => slot.unit === place)}
          ranOut={ranOut}
          messages={messages}
          message={messages.find(aboutUnit(place)) ?? null}
        />
      ))}
      {external.length ? (
        <section className={external.length > 1 ? "external many" : "external"} aria-label="External">
          <Slots printerId={printerId} slots={external} />
          <p>{external.length === 1 ? "External spool" : "External spools"}</p>
        </section>
      ) : null}
    </CardSection>
  );
}

/** A filament unit, "AMS 1", with its humidity and temperature as "18% RH · 27°". */
function FilamentUnit({
  printerId,
  name,
  unit,
  slots,
  ranOut,
  messages,
  message,
}: {
  printerId: string;
  name: string;
  unit: Unit;
  slots: Slot[];
  ranOut?: Slot | null;
  messages: PrinterError[];
  message: PrinterError | null;
}) {
  const climate = [
    unit.humidity != null
      ? { text: `${Math.round(unit.humidity)}% RH`, spoken: `Humidity ${Math.round(unit.humidity)}%` }
      : null,
    unit.temperature != null ? { text: `${unit.temperature}°`, spoken: `Temperature ${unit.temperature}°` } : null,
  ].filter((part) => part != null);
  return (
    <section className={message ? `unit flagged ${message.level}` : "unit"} aria-label={name}>
      <header>
        <h4>
          {name}
          {message ? <CautionMark error={message} /> : null}
        </h4>
        {climate.length ? (
          <p>
            {climate.map((part, index) => (
              <span key={part.spoken}>
                {index > 0 ? <span aria-hidden="true"> · </span> : null}
                <span aria-hidden="true">{part.text}</span>
                <span className="visually-hidden">{part.spoken}</span>
              </span>
            ))}
          </p>
        ) : null}
      </header>
      {message ? <PlaceMessage error={message} /> : null}
      <Slots printerId={printerId} slots={slots} unit={{ name, id: unit.id }} ranOut={ranOut} messages={messages} />
    </section>
  );
}

function Slots({
  printerId,
  slots,
  unit,
  ranOut,
  messages = [],
}: {
  printerId: string;
  slots: Slot[];
  unit?: SlotUnit;
  ranOut?: Slot | null;
  messages?: PrinterError[];
}) {
  return (
    <div className="slots">
      {slots.map((slot) => (
        <OneSlot
          key={`${slot.unit ?? "-"}-${slot.external ? "x" : ""}${slot.index}`}
          slot={slot}
          printerId={printerId}
          unit={unit}
          ranOut={slot === ranOut}
          message={
            slot.external || slot.unit == null ? null : (messages.find(aboutSlot(slot.unit, slot.index)) ?? null)
          }
        />
      ))}
    </div>
  );
}

function RanOut({ slot }: { slot: Slot }) {
  return (
    <p className="slot empty-slot ran-out">
      <span>{slot.index}</span>
      <strong>
        <i aria-hidden="true" />
        Empty<span className="visually-hidden">, ran out</span>
      </strong>
    </p>
  );
}

function OneSlot({
  slot,
  printerId,
  unit,
  ranOut,
  message,
}: {
  slot: Slot;
  printerId: string;
  unit?: SlotUnit;
  ranOut: boolean;
  message: PrinterError | null;
}) {
  if (ranOut) return <RanOut slot={slot} />;
  if (slot.unreported && slot.holder && !slot.loaded) {
    return <HeldSlot slot={slot} printerId={printerId} unit={unit} message={message} />;
  }
  const content = <SlotContent slot={slot} message={message} />;
  if (!slot.loaded) return <p className="slot empty-slot">{content}</p>;
  return (
    <SlotWithDetails slot={slot} printerId={printerId} unit={unit} message={message}>
      {content}
    </SlotWithDetails>
  );
}

/** How often a held slot reads which spool is in it again. */
const REREAD_MS = 30_000;

/**
 * An external holder its printer reports empty, which it cannot tell from one with a spool in it
 * (a Prusa printer): empty until you assign a spool, then that spool.
 */
function HeldSlot({
  slot,
  printerId,
  unit,
  message,
}: {
  slot: Slot;
  printerId: string;
  unit?: SlotUnit;
  message: PrinterError | null;
}) {
  const [again, refresh] = useReread();
  const answer = useSlotSpool(slot, printerId, unit ?? {}, again);
  const shown = heldAs(slot, answer);
  const content = <SlotContent slot={shown} message={message} />;
  if (answer.spool.state === "unread") {
    return (
      <p className="slot empty-slot">
        {content}
        <button type="button" className="text-link" onClick={refresh}>
          Try again
        </button>
      </p>
    );
  }
  if (!shown.loaded && !answer.place) return <p className="slot empty-slot">{content}</p>;
  return (
    <SlotWithDetails
      slot={shown}
      printerId={printerId}
      unit={unit}
      message={message}
      onAssigned={refresh}
      reread={again}
    >
      {content}
    </SlotWithDetails>
  );
}

/**
 * A count that goes up when the slot's spool should be read again: on `refresh`, and every so
 * often, as another tab or device may put a spool there.
 */
function useReread(): [number, () => void] {
  const [again, setAgain] = useState(0);
  const refresh = useCallback(() => setAgain((n) => n + 1), []);
  useEffect(() => {
    const timer = setInterval(refresh, REREAD_MS);
    return () => clearInterval(timer);
  }, [refresh]);
  return [again, refresh];
}

/** The slot as the card shows it: loaded with the spool put in its place, by its material and color. */
function heldAs(slot: Slot, answer: SlotAnswer): Slot {
  if (answer.spool.state !== "found") return slot;
  const { material, hex } = answer.spool.spool;
  return { ...slot, loaded: true, material: material ?? null, color: hex ?? null };
}

function SlotContent({ slot, message }: { slot: Slot; message: PrinterError | null }) {
  return (
    <>
      <span>
        {slot.color ? <i style={{ background: slot.color }} aria-hidden="true" /> : null}
        {slot.external ? `Ext ${slot.index}` : slot.index}
        {message ? <CautionMark error={message} /> : null}
      </span>
      <strong title={slotLabel(slot)}>{slotLabel(slot)}</strong>
      {slot.remaining != null ? <Remaining percent={slot.remaining} color={slot.color} /> : null}
    </>
  );
}

/** How much is left, as a bar in the filament's own color and a percentage. */
function Remaining({ percent, color }: { percent: number; color: string | null }) {
  const rounded = Math.round(percent);
  return (
    <small className="remaining">
      <b aria-hidden="true">
        <b style={{ width: `${rounded}%`, background: color ?? undefined }} />
      </b>
      {rounded}%<span className="visually-hidden"> left</span>
    </small>
  );
}
