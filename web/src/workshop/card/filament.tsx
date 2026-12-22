import "./detail.css";
import type { Unit } from "../data/details";
import { aboutSlot, aboutUnit, type PrinterError } from "../data/errors";
import type { Slot } from "../data/printers";
import type { SlotUnit } from "../data/slot-spool";
import { SlotWithDetails } from "./filament-details";
import { HeldSlot, manualHolder } from "./held-slot";
import { CautionMark, PlaceMessage } from "./place-message";
import { CardSection } from "./section";
import { SlotContent } from "./slot-content";

type FilamentProps = {
  printerId: string;
  slots: Slot[];
  units: Unit[];
  ranOut?: Slot | null;
  messages?: PrinterError[] | undefined;
};

/** A linked cloud view can show inventory but not stale local sensor readings. */
export function CardFilament({ manualOnly, ...props }: FilamentProps & { manualOnly?: boolean }) {
  const { slots, units, printerId } = props;
  const [first] = slots;
  if (!units.length && (!first || (slots.length === 1 && manualHolder(first)))) {
    return <HeldSlot printerId={printerId} slot={first} standalone />;
  }
  if (!slots.length || manualOnly) return null;
  return <ReportedFilament {...props} />;
}

/**
 * The loaded filament. A printer with units, such as Bambu AMS units, shows each unit with its
 * humidity and temperature, then any external spools; one without shows its slots as they are.
 * The slot a runout names shows Empty with the paused dot until the error clears. A slot or unit a
 * message is about gets a caution mark (Figma, Printer messages): a slot's details say what is
 * wrong, and a unit, which has no details to open, shows the message under its header.
 */
function ReportedFilament({ printerId, slots, units, ranOut, messages = [] }: FilamentProps) {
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
  ranOut?: Slot | null | undefined;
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
  ranOut?: Slot | null | undefined;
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
  unit?: SlotUnit | undefined;
  ranOut: boolean;
  message: PrinterError | null;
}) {
  if (ranOut) return <RanOut slot={slot} />;
  if (manualHolder(slot)) return <HeldSlot slot={slot} printerId={printerId} />;
  const content = <SlotContent slot={slot} message={message} />;
  if (!slot.loaded) return <p className="slot empty-slot">{content}</p>;
  return (
    <SlotWithDetails slot={slot} printerId={printerId} unit={unit} message={message}>
      {content}
    </SlotWithDetails>
  );
}
