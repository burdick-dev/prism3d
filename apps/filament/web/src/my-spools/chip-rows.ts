import { html, nothing } from "lit";
import { chip } from "../catalog/presentation";
import { brandsOf, sameBrand } from "../data/spool-brands";
import { materialsOf, outOfStock, placeOptions, type SpoolFilters } from "../data/spool-filters";
import type { Shelf } from "../data/spools";
import { capabilities } from "../host";
import { materialName } from "../material";
import type { Menu } from "../menu";
import type { Change } from "./counts";

type Row = { shelf: Shelf; filters: SpoolFilters; change: Change };
const SHOWN_BRANDS = 5;

export function chipRows(row: Row, narrow: boolean, menu: Menu) {
  return html`
    ${outOfStock(row.filters) ? nothing : placeFilter(row)}
    ${narrow ? nothing : materials(row)}
    ${narrow ? nothing : brands(row, menu)}`;
}

function placeFilter({ shelf, filters, change }: Row) {
  const { printers } = capabilities();
  const places = placeOptions(shelf.groups).filter((option) => printers || option.group !== "printers");
  const { place } = filters;
  const missing = place && !places.some(({ code }) => code === place);
  function pick(event: Event) {
    if (!(event.currentTarget instanceof HTMLSelectElement)) return;
    const code = event.currentTarget.value;
    const group = places.find((option) => option.code === code)?.group;
    change({ place: code || null, in: code && group !== filters.in ? null : filters.in });
  }
  return html`<select class=${`chip filament-inventory-chip filament-my-spools-place${place ? " on" : ""}`}
    aria-label="Place" data-choice=${place ?? ""} @change=${pick}>
    ${places.map(({ code, label }) => html`<option value=${code}>${label}</option>`)}
    ${missing ? html`<option value=${place}>No spools at ${place}</option>` : nothing}
  </select>`;
}

function materials({ shelf, filters, change }: Row) {
  const options = materialsOf(shelf.groups);
  if (options.length < 2) return nothing;
  return html`<div class="spool-materials filament-my-spools-filter-row" role="group" aria-label="Material">
    ${chip(!filters.material, () => change({ material: null }), "All materials")}
    ${options.map((material) => chip(filters.material === material, () => change({ material }), materialName(material)))}
  </div>`;
}

function brands({ shelf, filters, change }: Row, menu: Menu) {
  const options = brandsOf(shelf.groups);
  if (options.length < 2 && !filters.brand) return nothing;
  const chosen = filters.brand;
  return html`<div class="spool-materials spool-brands filament-my-spools-filter-row filament-my-spools-brands" role="group" aria-label="Brand">
    ${chip(!chosen, () => change({ brand: null }), "All brands")}
    ${options.slice(0, SHOWN_BRANDS).map((brand) => chip(chosen !== null && sameBrand(brand, chosen), () => change({ brand }), brand))}
    ${moreBrands(options.slice(SHOWN_BRANDS), chosen, menu, change)}
  </div>`;
}

function moreBrands(rest: string[], brand: string | null, menu: Menu, change: Change) {
  if (!rest.length) return nothing;
  const chosen = brand === null ? undefined : rest.find((name) => sameBrand(name, brand));
  const items = rest
    .sort((a, b) => a.localeCompare(b))
    .map((name) => ({ label: name, action: () => change({ brand: name }) }));
  return menu.render(`${chosen ?? "More brands"} ▾`, `chip filament-inventory-chip${chosen ? " on" : ""}`, items);
}
