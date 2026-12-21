import { materialName } from "../../material";
import { Chip } from "../catalog/filters";
import { brandsOf, sameBrand } from "../data/spool-brands";
import { materialsOf, outOfStock, placeOptions, type SpoolFilters } from "../data/spool-filters";
import type { Shelf } from "../data/spools";
import { useFilamentCapabilities } from "../host";
import { Menu } from "../menu";
import type { Change } from "./counts";

/** The brands with the most spools that get a chip of their own; the rest are under More brands. */
const SHOWN_BRANDS = 5;

type RowProps = { shelf: Shelf; filters: SpoolFilters; change: Change };

/** Phones keep the place picker but leave out the material and brand rows. */
export function ChipRows({ narrow, ...props }: RowProps & { narrow: boolean }) {
  return (
    <>
      {outOfStock(props.filters) ? null : <PlaceFilter {...props} />}
      {narrow ? null : <Materials {...props} />}
      {narrow ? null : <Brands {...props} />}
    </>
  );
}

/** Keep all occupied places available even when another filter hides their spools. */
function PlaceFilter({ shelf, filters, change }: RowProps) {
  const { printers } = useFilamentCapabilities();
  const places = placeOptions(shelf.groups).filter((option) => printers || option.group !== "printers");
  const { place } = filters;
  const missing = place && !places.some(({ code }) => code === place);
  function pick(code: string) {
    const group = places.find((option) => option.code === code)?.group;
    change({ place: code || null, in: code && group !== filters.in ? null : filters.in });
  }
  return (
    <select
      className={place ? "chip on" : "chip"}
      aria-label="Place"
      value={place ?? ""}
      onChange={(event) => pick(event.target.value)}
    >
      {places.map(({ code, label }) => (
        <option key={code} value={code}>
          {label}
        </option>
      ))}
      {missing ? <option value={place}>No spools at {place}</option> : null}
    </select>
  );
}

function Materials({ shelf, filters, change }: RowProps) {
  const materials = materialsOf(shelf.groups);
  if (materials.length < 2) return null;
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
    <div className="spool-materials" role="group" aria-label="Material">
      <Chip on={!filters.material} onClick={() => change({ material: null })}>
        All materials
      </Chip>
      {materials.map((material) => (
        <Chip key={material} on={filters.material === material} onClick={() => change({ material })}>
          {materialName(material)}
        </Chip>
      ))}
    </div>
  );
}

/**
 * All brands, the five with the most spools, and the rest by name under More brands. One brand needs
 * no row, unless a brand is chosen: All brands is then the way back from a brand no spool has.
 */
function Brands({ shelf, filters, change }: RowProps) {
  const brands = brandsOf(shelf.groups);
  if (brands.length < 2 && !filters.brand) return null;
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
    <div className="spool-materials spool-brands" role="group" aria-label="Brand">
      <Chip on={!filters.brand} onClick={() => change({ brand: null })}>
        All brands
      </Chip>
      {brands.slice(0, SHOWN_BRANDS).map((brand) => (
        <Chip
          key={brand}
          on={filters.brand !== null && sameBrand(brand, filters.brand)}
          onClick={() => change({ brand })}
        >
          {brand}
        </Chip>
      ))}
      <MoreBrands rest={brands.slice(SHOWN_BRANDS)} brand={filters.brand} change={change} />
    </div>
  );
}

/** The other brands by name; the chip reads the brand chosen from them, while it is chosen. */
function MoreBrands({ rest, brand, change }: { rest: string[]; brand: string | null; change: Change }) {
  if (rest.length === 0) return null;
  const chosen = brand === null ? undefined : rest.find((name) => sameBrand(name, brand));
  return (
    <Menu
      trigger={`${chosen ?? "More brands"} ▾`}
      className={chosen ? "chip on" : "chip"}
      items={rest
        .sort((a, b) => a.localeCompare(b))
        .map((name) => ({ label: name, action: () => change({ brand: name }) }))}
    />
  );
}
