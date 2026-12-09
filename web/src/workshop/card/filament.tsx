import "./detail.css";
import type { Unit } from "../data/details";
import { type Slot, slotLabel } from "../data/printers";
import { SlotWithDetails } from "./filament-details";
import { CardSection } from "./section";

/**
 * The loaded filament. A printer with units, such as Bambu AMS units, shows each unit with its
 * humidity and temperature, then any external spools; one without shows its slots as they are.
 */
export function CardFilament({ slots, units }: { slots: Slot[]; units: Unit[] }) {
  if (slots.length === 0) return null;
  const external = slots.filter((slot) => slot.external);
  const loose = slots.filter((slot) => !slot.external && slot.unit == null);
  return (
    <CardSection title="Filament">
      {loose.length ? <Slots slots={loose} /> : null}
      {units.map((unit, place) => (
        <FilamentUnit
          key={unit.name}
          name={unit.name}
          unit={unit}
          slots={slots.filter((slot) => slot.unit === place)}
        />
      ))}
      {external.length ? <FilamentUnit name="External" slots={external} /> : null}
    </CardSection>
  );
}

function FilamentUnit({ name, unit, slots }: { name: string; unit?: Unit; slots: Slot[] }) {
  return (
    <section className="unit" aria-label={name}>
      <header>
        <h4>{name}</h4>
        {unit?.humidity != null ? (
          <span>
            <span className="visually-hidden">Humidity </span>
            {Math.round(unit.humidity)}%
          </span>
        ) : null}
        {unit?.temperature != null ? (
          <span>
            <span className="visually-hidden">Temperature </span>
            {unit.temperature}°
          </span>
        ) : null}
      </header>
      <Slots slots={slots} unit={unit ? name : undefined} />
    </section>
  );
}

function Slots({ slots, unit }: { slots: Slot[]; unit?: string }) {
  return (
    <div className="slots">
      {slots.map((slot) => {
        const key = `${slot.unit ?? "-"}-${slot.external ? "x" : ""}${slot.index}`;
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
      {slot.remaining != null ? <Remaining percent={slot.remaining} /> : null}
    </>
  );
}

function Remaining({ percent }: { percent: number }) {
  const rounded = Math.round(percent);
  return (
    <small className="remaining">
      <b aria-hidden="true">
        <b style={{ width: `${rounded}%` }} />
      </b>
      {rounded}%<span className="visually-hidden"> left</span>
    </small>
  );
}
