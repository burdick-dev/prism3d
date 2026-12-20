import { type ReactNode, useContext } from "react";
import { materialName } from "../../material";
import type { Climate } from "../data/place-climate";
import { byMaterial, type Chip, type PlaceCard, placeSummary } from "../data/places";
import { colorKey } from "../data/spools";
import { condensed, gridOf } from "../data/spots";
import { StockChange } from "../frame";
import { Link } from "../link";
import { Swatch } from "../swatch";
import { Assign } from "./assign-spool";
import { PlaceClimate } from "./climate";
import { PLACE_CODE } from "./place-code";
import { Chips, PlaceGrid } from "./place-grid";

/** A place's page, at its code. */
export const placeHref = (code: string) => `/filament/places/${encodeURIComponent(code)}`;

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

/** What a row without a filament is called. */
const OTHER = "Other";

/** A material row's place view: that material, or the spools with no filament, which have none. */
const materialSearch = (material: string | null) =>
  material ? `?material=${encodeURIComponent(material)}` : "?view=every&filament=unknown";

/** A place too big or too wide to draw, by material with its colors (Figma 149:2590, 230:2481). */
function Materials({ place, note }: { place: PlaceCard; note: string }) {
  return (
    <>
      <ul className="place-materials">
        {byMaterial(place.spools).map((row) => (
          <li key={row.material ?? ""}>
            <Link
              href={placeHref(place.code) + materialSearch(row.material)}
              aria-label={`${row.material ? materialName(row.material) : OTHER} in ${place.name}: ${row.count}`}
            >
              <strong>{row.material ? materialName(row.material) : OTHER}</strong>
              <span>{row.count}</span>
              <span className="place-swatches" aria-hidden="true">
                {row.colors.map((color) => (
                  <Swatch key={colorKey(color)} hex={color.hex} hexes={color.hexes} size={20} />
                ))}
              </span>
              {row.more > 0 ? <small>+{row.more}</small> : null}
              <span className="place-material-open" aria-hidden="true">
                ›
              </span>
            </Link>
          </li>
        ))}
      </ul>
      <footer className="place-crowded">
        <p>{note}</p>
        <Link href={placeHref(place.code)}>Open {place.name} →</Link>
      </footer>
    </>
  );
}

/** What a stored place shows: its grid, or its spools by material when it is too big or too wide. */
function StoredSpools({ place, narrow }: { place: PlaceCard; narrow: boolean }) {
  const grid = gridOf(place);
  if (condensed(grid, place.spools.length, narrow)) return <Materials place={place} note={grid ? TOO_BIG : TOO_MANY} />;
  if (grid) return <PlaceGrid grid={grid} spools={place.spools} />;
  return <Chips spools={place.spools} pairs={place.kind !== "dryer"} />;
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
  const assign = useContext(Assign);
  const links = (
    <p className="place-links">
      <Link className="text-link" href={placeHref(place.code) + PLACE_CODE} aria-label={`Code for ${place.name}`}>
        Code
      </Link>
      <StockChange>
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
      </StockChange>
    </p>
  );
  return (
    <section className={`place-card ${place.kind}`} aria-label={place.name}>
      <Head name={place.name} href={placeHref(place.code)} summary={placeSummary(place)} links={links} />
      <PlaceClimate climate={climate} />
      <StoredSpools place={place} narrow={narrow} />
      {place.kind === "dryer" && assign ? (
        <button
          type="button"
          className="place-empty"
          aria-label={`Add a spool to ${place.name}`}
          onClick={() => assign({ place, position: null })}
        >
          Add a spool
        </button>
      ) : null}
      {place.kind === "dryer" ? <p className="place-note">Putting a spool in a dryer does not record drying.</p> : null}
    </section>
  );
}
