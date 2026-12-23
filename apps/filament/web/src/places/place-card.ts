import { html, nothing, type TemplateResult } from "lit";
import { byMaterial, type PlaceCard, placeSummary } from "../data/places";
import { condensed, gridOf } from "../data/spots";
import { stockChange } from "../frame";
import { link } from "../link";
import { materialName } from "../material";
import { swatch } from "../swatch";
import { placeClimate } from "./climate";
import { PLACE_CODE } from "./place-code";
import { chips, placeGrid, spoolChip } from "./place-grid";

export const PLACES = "/filament/places";
export const placeHref = (code: string) => `${PLACES}/${encodeURIComponent(code)}`;

export function placeHead(name: string, summary: string, href?: string, links?: TemplateResult) {
  return html`<header class="filament-places-head place-head">
    <div class="filament-places-head-text"><h3 class="filament-places-title">
      ${href ? link(href, name, { className: "filament-places-title-link" }) : name}
    </h3><p class="filament-places-note">${summary}</p></div>
    ${links ?? nothing}
  </header>`;
}

const TOO_MANY = "Too many to list here. Open the place to search and filter its spools.";
const TOO_BIG = "Too big to show here. Open the place to see its columns and rows, or to search and filter its spools.";

function materials(place: PlaceCard, note: string) {
  return html`<ul class="filament-places-materials place-materials">
    ${byMaterial(place.spools).map(({ material, count, colors, more }) => {
      const query = material ? `?material=${encodeURIComponent(material)}` : "?view=every&filament=unknown";
      const name = material ? materialName(material) : "Other";
      return html`<li>${link(
        placeHref(place.code) + query,
        html`
        <strong class="filament-places-material-name">${name}</strong><span class="filament-places-material-count">${count}</span>
        <span class="filament-places-swatches place-swatches" aria-hidden="true">
          ${colors.map((color) => html`<span class="filament-places-overlap">${swatch({ ...color, size: 20 })}</span>`)}
        </span>
        ${more ? html`<small class="filament-places-swatch-more">+${more}</small>` : nothing}
        <span class="filament-places-material-open place-material-open" aria-hidden="true">›</span>`,
        { label: `${name} in ${place.name}: ${count}`, className: "filament-places-material-link" },
      )}
      </li>`;
    })}
    </ul>
    <footer class="filament-places-crowded place-crowded"><p class="filament-places-note filament-places-crowded-note">${note}</p>
      ${link(placeHref(place.code), `Open ${place.name} →`, { className: "filament-places-crowded-link" })}</footer>`;
}

function storedSpools(place: PlaceCard, narrow: boolean) {
  const grid = gridOf(place);
  if (condensed(grid, place.spools.length, narrow)) return materials(place, grid ? TOO_BIG : TOO_MANY);
  if (grid) return placeGrid(grid, place.spools);
  return place.kind === "dryer"
    ? html`<div class="filament-places-chips dryer-layout">
    ${place.spools.map((chip) => spoolChip(chip, undefined, "filament-places-dryer-chip"))}
  </div>`
    : chips(place.spools, true);
}

export function storageCard(
  place: PlaceCard,
  narrow: boolean,
  edit: () => void,
  dry: () => void,
  assign: (() => void) | undefined,
) {
  const dryer = place.kind === "dryer";
  const links = html`<p class="filament-places-links place-links">
    ${link(placeHref(place.code) + PLACE_CODE, "Code", { className: "filament-places-link text-link", label: `Code for ${place.name}` })}
    ${stockChange(html`
      ${
        dryer
          ? html`<button type="button" class="filament-places-link text-link" aria-label=${`Record drying in ${place.name}`} @click=${dry}>
        Record drying
      </button>`
          : nothing
      }
      <button type="button" class="filament-places-link text-link" @click=${edit}>Edit</button>`)}
  </p>`;
  return html`<section class=${`filament-places-card place-card ${place.kind}`} aria-label=${place.name}>
    ${placeHead(place.name, placeSummary(place), placeHref(place.code), links)}
    ${placeClimate(place.code)}
    ${storedSpools(place, narrow)}
    ${
      dryer && assign
        ? html`<button type="button" class="filament-places-empty place-empty" aria-label=${`Add a spool to ${place.name}`} @click=${assign}>
      Add a spool
    </button>`
        : nothing
    }
    ${dryer ? html`<p class="filament-places-note place-note">Putting a spool in a dryer does not record drying.</p>` : nothing}
  </section>`;
}
