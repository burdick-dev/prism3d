import "./detail.css";
import type { Unit } from "../data/details";
import { aboutSlot, aboutUnit, type PrinterError } from "../data/errors";
import { type Slot, slotLabel } from "../data/printers";
import type { SlotUnit } from "../data/slot-spool";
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
      {slots.map((slot) => {
        const message = slot.external || slot.unit == null ? null : messages.find(aboutSlot(slot.unit, slot.index));
        const key = `${slot.unit ?? "-"}-${slot.external ? "x" : ""}${slot.index}`;
        if (slot === ranOut) {
          return (
            <p key={key} className="slot empty-slot ran-out">
              <span>{slot.index}</span>
              <strong>
                <i aria-hidden="true" />
                Empty<span className="visually-hidden">, ran out</span>
              </strong>
            </p>
          );
        }
        const content = <SlotContent slot={slot} message={message ?? null} />;
        if (!slot.loaded) {
          return (
            <p key={key} className="slot empty-slot">
              {content}
            </p>
          );
        }
        return (
          <SlotWithDetails key={key} slot={slot} printerId={printerId} unit={unit} message={message ?? null}>
            {content}
          </SlotWithDetails>
        );
      })}
    </div>
  );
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
