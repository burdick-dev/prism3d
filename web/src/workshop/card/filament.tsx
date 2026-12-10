import "./detail.css";
import type { Unit } from "../data/details";
import { type Slot, slotLabel } from "../data/printers";
import { SlotWithDetails } from "./filament-details";
import { CardSection } from "./section";

/**
 * The loaded filament. A printer with units, such as Bambu AMS units, shows each unit with its
 * humidity and temperature, then any external spools; one without shows its slots as they are.
 * The slot a runout names shows Empty with the paused dot until the error clears.
 */
export function CardFilament({ slots, units, ranOut }: { slots: Slot[]; units: Unit[]; ranOut?: Slot | null }) {
  if (slots.length === 0) return null;
  const external = slots.filter((slot) => slot.external);
  const loose = slots.filter((slot) => !slot.external && slot.unit == null);
  return (
    <CardSection title="Filament">
      {loose.length ? <Slots slots={loose} ranOut={ranOut} /> : null}
      {units.map((unit, place) => (
        <FilamentUnit
          key={unit.name}
          name={unit.name}
          unit={unit}
          slots={slots.filter((slot) => slot.unit === place)}
          ranOut={ranOut}
        />
      ))}
      {external.length ? (
        <section className="external" aria-label="External">
          <Slots slots={external} />
          <p>{external.length === 1 ? "External spool" : "External spools"}</p>
        </section>
      ) : null}
    </CardSection>
  );
}

/** A filament unit, "AMS 1", with its humidity and temperature as "18% RH · 27°". */
function FilamentUnit({
  name,
  unit,
  slots,
  ranOut,
}: {
  name: string;
  unit: Unit;
  slots: Slot[];
  ranOut?: Slot | null;
}) {
  const climate = [
    unit.humidity != null
      ? { text: `${Math.round(unit.humidity)}% RH`, spoken: `Humidity ${Math.round(unit.humidity)}%` }
      : null,
    unit.temperature != null ? { text: `${unit.temperature}°`, spoken: `Temperature ${unit.temperature}°` } : null,
  ].filter((part) => part != null);
  return (
    <section className="unit" aria-label={name}>
      <header>
        <h4>{name}</h4>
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
      <Slots slots={slots} unit={name} ranOut={ranOut} />
    </section>
  );
}

function Slots({ slots, unit, ranOut }: { slots: Slot[]; unit?: string; ranOut?: Slot | null }) {
  return (
    <div className="slots">
      {slots.map((slot) => {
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
        const content = <SlotContent slot={slot} />;
        if (!slot.loaded) {
          return (
            <p key={key} className="slot empty-slot">
              {content}
            </p>
          );
        }
        return (
          <SlotWithDetails key={key} slot={slot} unit={unit}>
            {content}
          </SlotWithDetails>
        );
      })}
    </div>
  );
}

function SlotContent({ slot }: { slot: Slot }) {
  return (
    <>
      <span>
        {slot.color ? <i style={{ background: slot.color }} aria-hidden="true" /> : null}
        {slot.external ? `Ext ${slot.index}` : slot.index}
      </span>
      <strong title={slotLabel(slot)}>{slotLabel(slot)}</strong>
      {slot.remaining != null ? <Remaining percent={slot.remaining} color={slot.color} /> : null}
    </>
  );
}

/** How much is left, as a bar in the filament's own colour and a percentage. */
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
