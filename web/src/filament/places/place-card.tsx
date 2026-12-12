import type { ReactNode } from "react";
import type { Climate } from "../data/place-climate";
import { byMaterial, type Chip, type PlaceCard, placeSummary } from "../data/places";
import { CROWDED, condensed, gridOf } from "../data/spots";
import { Link } from "../link";
import { Swatch } from "../swatch";
import { PlaceClimate } from "./climate";
import { PLACE_CODE } from "./place-code";
import { Chips, PlaceGrid } from "./place-grid";

export const placeHref = (id: string) => `/filament/places/${encodeURIComponent(id)}`;

export function Head({
  name,
  href,
  summary,
  links,
}: {
  name: string;
  href?: string;
  summary: string;
  links?: ReactNode;
}) {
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

/** Why a place is shown by material instead of one by one, as its card says it. */
const TOO_MANY = "Too many to list here. Open the place to search and filter its spools.";
const TOO_BIG = "Too big to show here. Open the place to see its columns and rows, or to search and filter its spools.";

/** A place too big or too wide to draw, by material with its colors (Figma 149:2590, 230:2481). */
function Materials({ place, note }: { place: PlaceCard; note: string }) {
  return (
    <>
      <ul className="place-materials">
        {byMaterial(place.spools).map((row) => (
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
        <p>{note}</p>
        <Link href={placeHref(place.id)}>Open {place.name} →</Link>
      </footer>
    </>
  );
}

/** What a stored place shows: its grid, or its spools by material when it is too big or too wide. */
function StoredSpools({ place, narrow }: { place: PlaceCard; narrow: boolean }) {
  const grid = gridOf(place);
  if (condensed(grid, place.spools.length, narrow)) return <Materials place={place} note={grid ? TOO_BIG : TOO_MANY} />;
  return grid ? <PlaceGrid grid={grid} spools={place.spools} /> : <Chips spools={place.spools} />;
}

/** A shelf, cabinet or dryer on Places, with the spools in it. A dryer can record drying. */
export function StorageCard({
  place,
  narrow,
  climate,
  onEdit,
  onDry,
}: {
  place: PlaceCard;
  narrow: boolean;
  climate?: Climate;
  onEdit: (place: PlaceCard) => void;
  onDry: (place: PlaceCard, spools: Chip[]) => void;
}) {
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
          onClick={() => onDry(place, place.spools)}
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
      <Head name={place.name} href={placeHref(place.id)} summary={placeSummary(place)} links={links} />
      <PlaceClimate climate={climate} />
      <StoredSpools place={place} narrow={narrow} />
      {place.kind === "dryer" ? <p className="place-note">Putting a spool in a dryer does not record drying.</p> : null}
    </section>
  );
}

/** A workshop printer, with the spools in it. Its slots come in a later step. */
export function PrinterCard({ place }: { place: PlaceCard }) {
  return (
    <section className="place-card printer" aria-label={place.name}>
      <Head name={place.name} href={placeHref(place.id)} summary={placeSummary(place)} />
      {place.spools.length > CROWDED ? <Materials place={place} note={TOO_MANY} /> : <Chips spools={place.spools} />}
    </section>
  );
}
