import { html, nothing } from "lit";
import { type Color, colorHref } from "../data/catalog";
import { withFrom } from "../data/printer-slot";
import { link } from "../link";
import { swatch } from "../swatch";
import { panelHead } from "./settings";

export function colorNotes(color: Color, owned: number): string {
  return [
    color.transmission_distance !== null ? `TD ${color.transmission_distance}` : null,
    owned > 0 ? `You own ${owned}` : null,
  ]
    .filter(Boolean)
    .join(" · ");
}

export function colors(colors: readonly Color[], owned: Readonly<Record<string, number>>, from: string, id: string) {
  return html`<section class="filament-panel colors filament-filament-detail-panel" aria-labelledby=${id}>
    ${panelHead(id, "Colors", "filament-filament-detail", "Open a color for its codes, sizes and label · TD is transmission distance")}
    <ul class="filament-filament-detail-color-list">
      ${colors.map((color) => colorTile(color, owned[color.id] ?? 0, from))}
    </ul>
  </section>`;
}

function colorTile(color: Color, count: number, from: string) {
  const notes = colorNotes(color, count);
  return html`<li class=${`filament-filament-detail-color${count > 0 ? " owned" : ""}`}>
    ${swatch({ hex: color.hex, hexes: color.hexes, size: 28 })}
    <div class="filament-filament-detail-color-text">
      ${link(withFrom(colorHref(color.id), from), color.name, { className: "name filament-filament-detail-name filament-filament-detail-color-link" })}
      ${notes ? html`<p class="notes filament-filament-detail-notes filament-filament-detail-color-notes">${notes}</p>` : nothing}
    </div>
  </li>`;
}
