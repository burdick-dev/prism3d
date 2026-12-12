import type { ReactNode } from "react";
import { counted } from "../data/format";
import { byMaterial, type Chip, CROWDED, chipText, type PlaceCard, placeSummary } from "../data/places";
import { Link } from "../link";
import { Swatch } from "../swatch";
import { PLACE_CODE } from "./place-code";

export const placeHref = (id: string) => `/filament/places/${encodeURIComponent(id)}`;

/** A spool on a place card (Figma Spool chip 145:2179); it opens the spool. */
export function SpoolChip({ chip }: { chip: Chip }) {
  const text = chipText(chip);
  return (
    <Link className="place-chip" href={`/filament/spools/${chip.number}`}>
      <Swatch hex={chip.color?.hex ?? null} hexes={chip.color?.hexes} size={24} />
      <span>
        <strong>{text.title}</strong>
        <small>{text.detail}</small>
      </span>
    </Link>
  );
}

function Head({ name, href, summary, links }: { name: string; href?: string; summary: string; links?: ReactNode }) {
  return (
    <header className="place-head">
      <div>
        <h3>{href ? <Link href={href}>{name}</Link> : name}</h3>
        <p>{summary}</p>
      </div>
      {links}
    </header>
  );
}

/**
 * A box inside storage, "Shelf A › Dry box 1" (Figma 145:2244), with its free room. In a crowded
 * place it keeps its name and Edit, and its spools are counted with the rest by material.
 */
function Box({
  parent,
  box,
  crowded,
  onEdit,
}: {
  parent: string;
  box: PlaceCard;
  crowded: boolean;
  onEdit: (place: PlaceCard) => void;
}) {
  const free = box.capacity === null ? 0 : Math.max(0, box.capacity - box.spools.length);
  return (
    <section className="place-box" aria-label={`${parent} › ${box.name}`}>
      <header>
        <h4>
          <Link href={placeHref(box.id)}>
            {parent} › {box.name}
          </Link>
        </h4>
        {box.capacity !== null ? (
          <p>
            {box.spools.length} of {box.capacity}
          </p>
        ) : null}
        <button type="button" className="text-link" onClick={() => onEdit(box)}>
          Edit
        </button>
      </header>
      {crowded ? null : box.spools.map((chip) => <SpoolChip key={chip.id} chip={chip} />)}
      {free > 0 && !crowded ? <p className="place-free">{free} free</p> : null}
    </section>
  );
}

/** "Too many to list here": a crowded place by material, with its colors (Figma 149:2590). */
function Materials({ place, spools }: { place: PlaceCard; spools: Chip[] }) {
  return (
    <>
      <ul className="place-materials">
        {byMaterial(spools).map((row) => (
          <li key={row.material}>
            <strong>{row.material}</strong>
            <span>{row.count}</span>
            <span className="place-swatches" aria-hidden="true">
              {row.colors.map((color) => (
                <Swatch key={color.id} hex={color.hex} hexes={color.hexes} size={20} />
              ))}
            </span>
            {row.more > 0 ? <small>+{row.more}</small> : null}
          </li>
        ))}
      </ul>
      <footer className="place-crowded">
        <p>Too many to list here. Open the place to search and filter its spools.</p>
        <Link href={placeHref(place.id)}>Open {place.name} →</Link>
      </footer>
    </>
  );
}

/** A shelf, rack, box or dryer on Places, with the boxes inside it. A dryer can record drying. */
export function StorageCard({
  place,
  boxes,
  onEdit,
  onDry,
}: {
  place: PlaceCard;
  boxes: PlaceCard[];
  onEdit: (place: PlaceCard) => void;
  onDry: (place: PlaceCard, spools: Chip[]) => void;
}) {
  const all = [...place.spools, ...boxes.flatMap((box) => box.spools)];
  const crowded = all.length > CROWDED;
  const links = (
    <p className="place-links">
      <Link className="text-link" href={placeHref(place.id) + PLACE_CODE} aria-label={`Code for ${place.name}`}>
        Code
      </Link>
      {place.kind === "dryer" ? (
        <button
          type="button"
          className="text-link"
          aria-label={`Record drying in ${place.name}`}
          onClick={() => onDry(place, all)}
        >
          Record drying
        </button>
      ) : null}
      <button type="button" className="text-link" onClick={() => onEdit(place)}>
        Edit
      </button>
    </p>
  );
  return (
    <section className={`place-card ${place.kind}`} aria-label={place.name}>
      <Head name={place.name} href={placeHref(place.id)} summary={placeSummary(place, all)} links={links} />
      {boxes.map((box) => (
        <Box key={box.id} parent={place.name} box={box} crowded={crowded} onEdit={onEdit} />
      ))}
      {crowded ? (
        <Materials place={place} spools={all} />
      ) : (
        <div className="place-chips">
          {place.spools.map((chip) => (
            <SpoolChip key={chip.id} chip={chip} />
          ))}
        </div>
      )}
      {place.kind === "dryer" ? <p className="place-note">Putting a spool in a dryer does not record drying.</p> : null}
    </section>
  );
}

/** A workshop printer, with the spools in it. Its slots come in a later step. */
export function PrinterCard({ place }: { place: PlaceCard }) {
  return (
    <section className="place-card printer" aria-label={place.name}>
      <Head name={place.name} href={placeHref(place.id)} summary={placeSummary(place, place.spools)} />
      {place.spools.length > CROWDED ? (
        <Materials place={place} spools={place.spools} />
      ) : (
        <div className="place-chips">
          {place.spools.map((chip) => (
            <SpoolChip key={chip.id} chip={chip} />
          ))}
        </div>
      )}
    </section>
  );
}

/** Spools in no place (Figma 145:2296). */
export function NotPlacedCard({ spools }: { spools: Chip[] }) {
  return (
    <section className="place-card" aria-label="Not placed">
      <Head name="Not placed" summary={spools.length ? counted(spools.length, "spool", "spools") : "No spools"} />
      {spools.length ? (
        <div className="place-chips">
          {spools.map((chip) => (
            <SpoolChip key={chip.id} chip={chip} />
          ))}
        </div>
      ) : null}
    </section>
  );
}
