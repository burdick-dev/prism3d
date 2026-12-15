import { filamentTitle, textOn } from "../data/filament";
import type { Filament, Slot } from "../data/printers";

const database = "https://openfilamentdatabase.org";

/** The panel's colored header: the filament's name and brand, and where the slot is. */
export function DetailsHeader({ slot, place }: { slot: Slot; place: string }) {
  return (
    <header
      className={slot.color ? textOn(slot.color) : undefined}
      style={slot.color ? { background: slot.color } : undefined}
    >
      <h4>{filamentTitle(slot)}</h4>
      {slot.filament?.brand ? <span className="brand">{slot.filament.brand}</span> : null}
      <p>{place}</p>
    </header>
  );
}

/** What is left, as a number and a bar. */
export function Remaining({ percent }: { percent: number }) {
  return (
    <div className="left">
      <dt>Remaining</dt>
      <dd>{Math.round(percent)}%</dd>
      <b aria-hidden="true">
        <b style={{ width: `${Math.round(percent)}%` }} />
      </b>
    </div>
  );
}

/** Where the catalog's details come from, when the printer's filament is in it. */
export function Source({ filament }: { filament: Filament | undefined }) {
  if (!filament?.cataloged) return null;
  return (
    <p className="source">
      Details from the{" "}
      <a href={database} target="_blank" rel="noreferrer">
        Open Filament Database
      </a>
      .
    </p>
  );
}
