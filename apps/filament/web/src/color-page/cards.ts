import { html, nothing } from "lit";
import { styleMap } from "lit/directives/style-map.js";
import { catalogSwatch } from "../catalog/swatches";
import type { Color, Filament, Size } from "../data/catalog";
import { grams, NONE, sourceName, swatchFill } from "../data/format";
import { panelHead, sizeName, storeLinks } from "../filament-page/settings";
import { colorStores, colorValues, productNote } from "./color-values";

const SCOPE = "filament-color-detail";

export function colorCard(color: Color, id: string, approximate?: string) {
  const source = color.sources["hex"];
  const shade = catalogSwatch(color, approximate);
  const fill = swatchFill(shade.hex, shade.hexes);
  const title = {
    sourced: "Catalog color",
    approximate: "Approximate swatch · No published color code",
    unknown: "No swatch · No published color code",
  }[shade.kind];
  const sourceNote = [color.hex, source ? sourceName(source) : null].filter(Boolean).join(" · ");
  return html`<section class="filament-panel color-card filament-color-detail-panel filament-color-detail-compact" aria-labelledby=${id}>
    ${panelHead(id, "Color", SCOPE, "Transmission distance (TD) describes how far light passes through the filament.")}
    <ul class="color-swatches filament-color-detail-swatches">
      <li class="filament-color-detail-swatch" data-swatch=${shade.kind}>
        <span class="color-block filament-color-detail-block" style=${styleMap({ background: fill, borderStyle: fill ? undefined : "dashed" })} aria-hidden="true"></span>
        <p class="name filament-color-detail-name">${title}</p>
        ${shade.kind === "sourced" ? html`<p class="notes filament-color-detail-notes">${sourceNote}</p>` : nothing}
      </li>
    </ul>
    <dl class="color-values filament-color-detail-values">
      ${colorValues(color).map(
        ({ label, value, source }) => html`<div class="filament-color-detail-value-row">
        <dt class="filament-color-detail-value-label">${label}</dt>
        <dd class="filament-color-detail-value-content">
          <span class="value filament-color-detail-value">${value}</span>
          <span class="source filament-color-detail-notes">${source}</span>
        </dd>
      </div>`,
      )}
    </dl>
  </section>`;
}

export function productDetails(filament: Filament, color: Color, id: string) {
  if (!color.sizes.length) return nothing;
  const several = filament.diameters.length > 1;
  const note = productNote(color);
  return html`<section class="filament-panel product-details filament-color-detail-panel filament-color-detail-compact" aria-labelledby=${id}>
    ${panelHead(id, "Product details", SCOPE, "For each size of this color")}
    <table class="filament-color-detail-products">
      <thead class="filament-color-detail-product-head"><tr>
        ${["Size", "SKU", "GTIN / EAN", "Empty spool"].map((name) => html`<th class="filament-color-detail-product-column" scope="col">${name}</th>`)}
      </tr></thead>
      <tbody class="filament-color-detail-product-body">${color.sizes.map((size) => productRow(size, several))}</tbody>
    </table>
    ${note ? html`<p class="notes filament-color-detail-notes">${note}</p>` : nothing}
    <div class="stores filament-color-detail-stores">${storeLinks(colorStores(color), SCOPE)}</div>
  </section>`;
}

function productRow(size: Size, several: boolean) {
  const { sku, barcode, empty_spool_weight: empty } = size;
  return html`<tr class="filament-color-detail-product-row">
    <th class="filament-color-detail-product-size" scope="row">${sizeName(size, several)}</th>
    ${productCell("SKU", sku, false)}
    ${productCell("GTIN", barcode, !!sku)}
    ${productCell("empty spool", empty === null ? null : grams(empty), !!sku || !!barcode)}
  </tr>`;
}

function productCell(label: string, value: string | null, separated: boolean) {
  return html`<td data-label=${label} class=${`filament-color-detail-product-cell${value === null ? " none" : ""}${separated ? " separated" : ""}`}>
    ${value ?? NONE}
  </td>`;
}
