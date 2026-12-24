import { html, nothing } from "lit";
import { displayColorName } from "../catalog/locale";
import { catalogSwatch } from "../catalog/swatches";
import { type Color, colorHref, type FilamentPage } from "../data/catalog";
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

export function colors(
  { filament, owned, localized_names, approximate_swatches }: FilamentPage,
  from: string,
  id: string,
) {
  return html`<section class="filament-panel colors filament-filament-detail-panel" aria-labelledby=${id}>
    ${panelHead(id, "Colors", "filament-filament-detail", "Names are shown in your language when there is a translation.")}
    <ul class="filament-filament-detail-color-list">
      ${filament.colors.map((color) =>
        colorTile(
          color,
          displayColorName(color.name, localized_names?.[color.id]),
          owned[color.id] ?? 0,
          from,
          approximate_swatches?.[color.id],
        ),
      )}
    </ul>
  </section>`;
}

function colorTile(color: Color, name: string, count: number, from: string, approximate?: string) {
  const notes = colorNotes(color, count);
  return html`<li class=${`filament-filament-detail-color${count > 0 ? " owned" : ""}`}>
    ${swatch({ ...catalogSwatch(color, approximate), size: 28 })}
    <div class="filament-filament-detail-color-text">
      ${link(withFrom(colorHref(color.id), from), name, { className: "name filament-filament-detail-name filament-filament-detail-color-link" })}
      ${notes ? html`<p class="notes filament-filament-detail-notes filament-filament-detail-color-notes">${notes}</p>` : nothing}
    </div>
  </li>`;
}
