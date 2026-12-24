import { html, nothing } from "lit";
import { type Card, filamentHref } from "../data/catalog";
import { counted, degrees, drying, summary } from "../data/format";
import { link } from "../link";
import { swatch } from "../swatch";
import "./swatches.css";

export function filamentCard(filament: Card) {
  const hidden = filament.color_count - filament.swatches.length;
  return html`
    <li class="filament-card filament-catalog-card">
      <div class="swatches filament-catalog-swatches" aria-hidden="true">
        ${filament.swatches.map((hex) => swatch({ hex }))}
        ${hidden > 0 ? html`<span class="more filament-catalog-meta">+${hidden}</span>` : nothing}
      </div>
      <div class="names">
        <p class="brand filament-catalog-meta">${filament.brand}</p>
        <h2 class="filament-catalog-name">${link(filamentHref(filament.id), filament.name, { className: "filament-catalog-link" })}</h2>
        <p class="meta filament-catalog-meta">${summary(filament.material, filament.diameters, filament.color_count)}</p>
      </div>
      <dl class="tiles filament-catalog-tiles">
        ${tile("Nozzle", degrees(filament.nozzle))}
        ${tile("Bed", degrees(filament.bed))}
        ${tile("Dry", drying(filament.drying))}
      </dl>
      ${
        filament.owned > 0
          ? html`<p class="owned filament-catalog-owned">You own ${counted(filament.owned, "spool", "spools")}</p>`
          : nothing
      }
    </li>
  `;
}

function tile(label: string, value: string) {
  return html`<div class="filament-catalog-tile">
    <dt class="filament-catalog-tile-label">${label}</dt>
    <dd class="filament-catalog-tile-value">${value}</dd>
  </div>`;
}
