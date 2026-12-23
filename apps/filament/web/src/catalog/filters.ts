import { html, nothing, type TemplateResult } from "lit";
import type { Facet, Family, Filters, Overview } from "../data/catalog";
import { materialName } from "../material";
import { chip } from "./presentation";

type Change = (next: Partial<Filters>) => void;
type Option<T extends string = string> = readonly [T, string];

const traits: readonly Option[] = [
  ["silk", "Silk"],
  ["matte", "Matte"],
  ["translucent", "Translucent"],
  ["contains_carbon_fiber", "Carbon fiber"],
  ["high_flow", "High flow"],
  ["glow", "Glow"],
];

/** The design's eight dots, in order. */
const families: readonly Option<Family>[] = [
  ["red", "Red"],
  ["orange", "Orange"],
  ["yellow", "Yellow"],
  ["green", "Green"],
  ["blue", "Blue"],
  ["purple", "Purple"],
  ["black", "Black"],
  ["white", "White"],
];

const materialFacets = (facets: readonly Facet[]) =>
  facets.map((facet) => ({ ...facet, name: materialName(facet.name) }));

export function filterRows(overview: Overview, filters: Filters, change: Change) {
  return html`<div class="filter-rows filament-catalog-filter-rows">
    ${facetRow({
      label: "Material",
      any: "Any material",
      more: "More materials",
      facets: materialFacets(overview.materials),
      shown: 6,
      value: filters.material,
      pick: (material) => change({ material }),
    })}
    ${facetRow({
      label: "Brand",
      any: "Any brand",
      more: "More brands",
      facets: overview.brands,
      shown: 4,
      value: filters.brand,
      pick: (brand) => change({ brand }),
    })}
    ${row(
      "Color",
      families.map(
        ([family, name]) => html`<button
      type="button" class=${`dot ${family} filament-catalog-dot`}
      aria-label=${name} aria-pressed=${filters.color === family ? "true" : "false"}
      @click=${() => change({ color: filters.color === family ? null : family })}
    ></button>`,
      ),
    )}
    ${row(
      "Trait",
      traits.map(([key, name]) =>
        chip(filters.trait === key, () => change({ trait: filters.trait === key ? null : key }), name),
      ),
    )}
  </div>`;
}

function row(label: string, content: readonly TemplateResult[]) {
  return html`<div class="filter-row filament-catalog-filter-row" role="group" aria-label=${label}>
    <span class="filter-label filament-catalog-filter-label" aria-hidden="true">${label}</span>
    ${content}
  </div>`;
}

type FacetRow = {
  label: string;
  any: string;
  more: string;
  facets: readonly Facet[];
  shown: number;
  value: string | null;
  pick: (id: string | null) => void;
};

const pairs = (facets: readonly Facet[]): Option[] => facets.map((facet) => [facet.id, facet.name]);

function facetRow({ label, any, more, facets, shown, value, pick }: FacetRow) {
  const rest = facets.slice(shown);
  const restValue = rest.some((facet) => facet.id === value) ? value : null;
  return html`${row(label, [
    chip(value === null, () => pick(null), any),
    ...facets
      .slice(0, shown)
      .map((facet) => chip(value === facet.id, () => pick(value === facet.id ? null : facet.id), facet.name)),
    html`${rest.length ? list(more, more, pairs(rest), restValue, pick) : nothing}`,
  ])}`;
}

export function filterLists(overview: Overview, filters: Filters, change: Change) {
  return html`<div class="filter-lists filament-catalog-filter-lists">
    ${list("Material", "Material: any", pairs(materialFacets(overview.materials)), filters.material, (material) => change({ material }))}
    ${list("Brand", "Brand: any", pairs(overview.brands), filters.brand, (brand) => change({ brand }))}
    ${list("Color", "Color", families, filters.color, (color) =>
      change({ color: families.find(([family]) => family === color)?.[0] ?? null }),
    )}
    ${list("Trait", "Trait", traits, filters.trait, (trait) => change({ trait }))}
  </div>`;
}

function list(
  label: string,
  any: string,
  options: readonly Option[],
  value: string | null,
  pick: (value: string | null) => void,
) {
  function change(event: Event) {
    if (event.currentTarget instanceof HTMLSelectElement) pick(event.currentTarget.value || null);
  }
  return html`<select class=${`chip filament-inventory-chip filament-catalog-select${value ? " on" : ""}`}
    aria-label=${label} data-choice=${value ?? ""} @change=${change}>
    <option value="">${any}</option>
    ${options.map(([id, name]) => html`<option value=${id}>${name}</option>`)}
  </select>`;
}
