import type { ReactNode } from "react";
import { materialName } from "../../material";
import type { Facet, Family, Filters, Overview } from "../data/catalog";

export type Change = (next: Partial<Filters>) => void;

/** The six traits the catalog filters by, by their Open Filament Database keys. */
export const traits: [string, string][] = [
  ["silk", "Silk"],
  ["matte", "Matte"],
  ["translucent", "Translucent"],
  ["contains_carbon_fiber", "Carbon fiber"],
  ["high_flow", "High flow"],
  ["glow", "Glow"],
];

/** The color dots, in the design's order. Gray has no dot. */
export const families: [Family, string][] = [
  ["red", "Red"],
  ["orange", "Orange"],
  ["yellow", "Yellow"],
  ["green", "Green"],
  ["blue", "Blue"],
  ["purple", "Purple"],
  ["black", "Black"],
  ["white", "White"],
];

const SHOWN_MATERIALS = 6;
const SHOWN_BRANDS = 4;

export function Chip({ on, onClick, children }: { on: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" className="chip" aria-pressed={on} onClick={onClick}>
      {children}
    </button>
  );
}

/** The filter rows on a desk: the most common materials and brands, color dots and traits. */
export function FilterRows({ overview, filters, change }: { overview: Overview; filters: Filters; change: Change }) {
  return (
    <div className="filter-rows">
      <FacetRow
        label="Material"
        any="Any material"
        more="More materials"
        facets={materialFacets(overview.materials)}
        shown={SHOWN_MATERIALS}
        value={filters.material}
        pick={(material) => change({ material })}
      />
      <FacetRow
        label="Brand"
        any="Any brand"
        more="More brands"
        facets={overview.brands}
        shown={SHOWN_BRANDS}
        value={filters.brand}
        pick={(brand) => change({ brand })}
      />
      <Row label="Color">
        {families.map(([family, name]) => (
          <button
            key={family}
            type="button"
            className={`dot ${family}`}
            aria-label={name}
            aria-pressed={filters.color === family}
            onClick={() => change({ color: filters.color === family ? null : family })}
          />
        ))}
      </Row>
      <Row label="Trait">
        {traits.map(([key, name]) => (
          <Chip
            key={key}
            on={filters.trait === key}
            onClick={() => change({ trait: filters.trait === key ? null : key })}
          >
            {name}
          </Chip>
        ))}
      </Row>
    </div>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
    <div className="filter-row" role="group" aria-label={label}>
      <span className="filter-label" aria-hidden="true">
        {label}
      </span>
      {children}
    </div>
  );
}

type FacetRowProps = {
  label: string;
  any: string;
  more: string;
  facets: Facet[];
  shown: number;
  value: string | null;
  pick: (id: string | null) => void;
};

/** "Any", the most common choices as chips, and the rest in a list. */
function FacetRow({ label, any, more, facets, shown, value, pick }: FacetRowProps) {
  const rest = facets.slice(shown);
  const inRest = rest.some((facet) => facet.id === value);
  return (
    <Row label={label}>
      <Chip on={value === null} onClick={() => pick(null)}>
        {any}
      </Chip>
      {facets.slice(0, shown).map((facet) => (
        <Chip key={facet.id} on={value === facet.id} onClick={() => pick(value === facet.id ? null : facet.id)}>
          {facet.name}
        </Chip>
      ))}
      {rest.length ? (
        <select
          className={inRest ? "chip on" : "chip"}
          aria-label={more}
          value={inRest ? (value ?? "") : ""}
          onChange={(event) => pick(event.target.value || null)}
        >
          <option value="">{more}</option>
          {rest.map((facet) => (
            <option key={facet.id} value={facet.id}>
              {facet.name}
            </option>
          ))}
        </select>
      ) : null}
    </Row>
  );
}

/** The material facets, each named as the page names its material; the id stays the catalog's. */
const materialFacets = (facets: Facet[]) => facets.map((facet) => ({ ...facet, name: materialName(facet.name) }));

/** The filters on a phone: one list each for material, brand, color and trait. */
export function FilterLists({ overview, filters, change }: { overview: Overview; filters: Filters; change: Change }) {
  const pairs = (facets: Facet[]): [string, string][] => facets.map((facet) => [facet.id, facet.name]);
  return (
    <div className="filter-lists">
      <List
        label="Material"
        any="Material: any"
        options={pairs(materialFacets(overview.materials))}
        value={filters.material}
      >
        {(material) => change({ material })}
      </List>
      <List label="Brand" any="Brand: any" options={pairs(overview.brands)} value={filters.brand}>
        {(brand) => change({ brand })}
      </List>
      <List label="Color" any="Color" options={families} value={filters.color}>
        {(color) => change({ color: families.find(([family]) => family === color)?.[0] ?? null })}
      </List>
      <List label="Trait" any="Trait" options={traits} value={filters.trait}>
        {(trait) => change({ trait })}
      </List>
    </div>
  );
}

type ListProps = {
  label: string;
  any: string;
  options: [string, string][];
  value: string | null;
  children: (value: string | null) => void;
};

function List({ label, any, options, value, children: pick }: ListProps) {
  return (
    <select
      className={value ? "chip on" : "chip"}
      aria-label={label}
      value={value ?? ""}
      onChange={(event) => pick(event.target.value || null)}
    >
      <option value="">{any}</option>
      {options.map(([id, name]) => (
        <option key={id} value={id}>
          {name}
        </option>
      ))}
    </select>
  );
}
