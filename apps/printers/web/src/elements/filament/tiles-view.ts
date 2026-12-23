import { html, nothing, type TemplateResult } from "lit";
import { repeat } from "lit/directives/repeat.js";
import { styleMap } from "lit/directives/style-map.js";
import type { Unit } from "../../fleet-data/details";
import { filamentSummary, filamentTitle } from "../../fleet-data/filament";
import { materialName } from "../../fleet-data/material";
import { type Slot, slotLabel } from "../../fleet-data/printers";
import { caution, placeMessage } from "./messages";
import { heldAnswer, notInstalled, readAnswer, type SlotRead } from "./slot-details";
import type { HeldSpool } from "./slot-inventory";
import { type filamentLayout, reportedHolder, type Tile } from "./slots";

export type OpenTile = (tile: Tile, slot: Slot, content: TemplateResult) => TemplateResult;
type TileBindings = { open: OpenTile; read: (tile: Tile) => SlotRead; retry: (tile: Tile) => void };

export function filamentView(layout: ReturnType<typeof filamentLayout>, bindings: TileBindings) {
  if (layout.kind === "none") return nothing;
  if (layout.kind === "standalone") {
    const [tile] = layout.tiles;
    if (!tile) return nothing;
    const view = holder(tile, bindings);
    if (view === nothing) return nothing;
    return section(
      html`<section class="printers-filament-slots printers-filament-standalone" aria-label="External">${view}</section>`,
    );
  }
  return section(html`
    ${layout.tiles.length ? slots(layout.tiles, bindings) : nothing}
    ${repeat(
      layout.groups,
      ({ unit }) => (unit.id === undefined ? `name:${unit.name}` : `id:${unit.id}`),
      ({ unit, tiles, message }) => html`
      <section class=${`printers-filament-unit ${message ? `flagged ${message.level}` : ""}`} aria-label=${unit.name}>
        <header class="printers-filament-unit-header"><h4 class="printers-filament-unit-name">${unit.name}${message ? caution(message, "unit") : nothing}</h4>${climate(unit)}</header>
        ${message ? placeMessage(message, "unit") : nothing}
        ${slots(tiles, bindings)}
      </section>`,
    )}
    ${layout.external.length ? external(layout.external, bindings) : nothing}
  `);
}

function section(content: TemplateResult) {
  return html`<section class="printers-filament-section"><h3 class="printers-filament-heading">Filament</h3>${content}</section>`;
}

function climate(unit: Unit) {
  if (unit.humidity == null && unit.temperature == null) return nothing;
  const humidity =
    unit.humidity == null
      ? nothing
      : climateReading(`${Math.round(unit.humidity)}% RH`, `Humidity ${Math.round(unit.humidity)}%`);
  const temperature =
    unit.temperature == null ? nothing : climateReading(`${unit.temperature}°`, `Temperature ${unit.temperature}°`);
  return html`<p class="printers-filament-climate">${humidity}${humidity !== nothing && temperature !== nothing ? html`<span aria-hidden="true"> · </span>` : nothing}${temperature}</p>`;
}

function climateReading(text: string, spoken: string) {
  return html`<span aria-hidden="true">${text}</span><span class="printers-filament-sr">${spoken}</span>`;
}

function external(tiles: readonly Tile[], bindings: TileBindings) {
  const many = tiles.length > 1;
  const modifier = many ? " many" : "";
  return html`<section class=${`printers-filament-external${modifier}`} aria-label="External">
    ${slots(tiles, bindings, !many)}<p class=${`printers-filament-external-caption${modifier}`}>${many ? "External spools" : "External spool"}</p>
  </section>`;
}

function slots(tiles: readonly Tile[], bindings: TileBindings, singleExternal = false) {
  return html`<div class=${`printers-filament-slots${singleExternal ? " single-external" : ""}`}>${repeat(
    tiles,
    (tile) => tile.id,
    (tile) => tileView(tile, bindings),
  )}</div>`;
}

function tileView(tile: Tile, bindings: TileBindings) {
  const { slot, kind } = tile;
  if (kind === "runout") {
    return html`<p class="printers-filament-tile empty-slot"><span class="printers-filament-index">${slot.index}</span>
      <strong class="printers-filament-label empty-slot ran-out"><i class="printers-filament-runout-dot" aria-hidden="true"></i>Empty<span class="printers-filament-sr">, ran out</span></strong></p>`;
  }
  if (kind === "holder") return html`<div class="printers-filament-manual">${holder(tile, bindings)}</div>`;
  const content = slotContent(tile);
  return slot.loaded
    ? bindings.open(tile, slot, content)
    : html`<p class="printers-filament-tile empty-slot">${content}</p>`;
}

function slotContent({ slot, message }: Tile) {
  const label = slotLabel(slot);
  return html`<span class="printers-filament-index">${swatch(slot.color)}${slot.external ? `Ext ${slot.index}` : slot.index}${message ? caution(message, "slot") : nothing}</span>
    <strong class=${`printers-filament-label${slot.loaded ? "" : " empty-slot"}`} title=${label}>${label}</strong>
    ${slot.remaining == null ? nothing : remaining(slot.remaining, slot.color)}`;
}

function swatch(color: string | null) {
  return color
    ? html`<i class="printers-filament-swatch" style=${styleMap({ backgroundColor: color })} aria-hidden="true"></i>`
    : nothing;
}

function remaining(percent: number, color: string | null) {
  const value = Math.round(percent);
  return html`<small class="printers-filament-remaining">
    <b class="printers-filament-tile-meter" aria-hidden="true"><b class="printers-filament-tile-meter-fill"
      style=${styleMap({ width: `${value}%`, backgroundColor: color ?? undefined })}></b></b>
    ${value}%<span class="printers-filament-sr"> left</span>
  </small>`;
}

function holder(tile: Tile, bindings: TileBindings) {
  const value = bindings.read(tile);
  if (tile.kind === "assumed-holder" && !readAnswer(value)?.place) return nothing;
  if (value.status === "not-installed") return notInstalled();
  const answer = heldAnswer(value);
  if (!answer) {
    return unreadHolder(tile.slot.index, value.status === "loading", () => bindings.retry(tile));
  }
  const slot = reportedHolder(tile.slot, answer.spool);
  const note = answer.spool ? "From your inventory." : "Assign a spool in Filament → Places.";
  return html`${bindings.open(tile, slot, holderContent(slot, answer.spool))}
    <p class="printers-filament-holder-status">
      ${
        value.status === "failed"
          ? html`Spool may be out of date. ${retry(() => bindings.retry(tile))}`
          : `${note} This printer does not report its filament.`
      }
    </p>`;
}

function holderContent(slot: Slot, spool: HeldSpool | null) {
  const material = slot.material ? materialName(slot.material) : null;
  const label = filamentTitle(slot);
  return html`<span class="printers-filament-index">${swatch(slot.color)}Ext ${slot.index}</span><strong
    class=${`printers-filament-label holder${slot.loaded ? "" : " empty-slot"}`} title=${label}>${label}</strong>${
      spool
        ? html`<small class="printers-filament-held-spool">${[spool.color && material, `${Math.round(spool.grams)} g`, spool.code].filter(Boolean).join(" · ")}</small>`
        : nothing
    }`;
}

function unreadHolder(index: number, checking: boolean, reload: () => void) {
  return html`<p class="printers-filament-tile"><span class="printers-filament-index">Ext ${index}</span>
    <strong class="printers-filament-label holder">${checking ? "Checking…" : "Spool unavailable"}</strong>
  </p><p class="printers-filament-holder-status">${checking ? "Reading your inventory." : retry(reload)}</p>`;
}

function retry(reload: () => void) {
  return html`<button type="button" class="printers-filament-link" @click=${reload}>Try again</button>`;
}

export function slotButton(
  tile: Tile,
  slot: Slot,
  content: TemplateResult,
  panel: { id: string; show: () => void; leave: () => void; details: TemplateResult | typeof nothing },
) {
  const expanded = panel.details !== nothing;
  const tone = !slot.loaded ? "empty-slot" : tile.message ? `loaded flagged ${tile.message.level}` : "loaded";
  return html`<div class="printers-filament-anchor" @mouseleave=${panel.leave}>
    <button type="button" class=${`printers-filament-tile ${tone}`}
      aria-expanded=${expanded ? "true" : "false"} aria-controls=${panel.id}
      @mouseenter=${panel.show} @focus=${panel.show} @click=${panel.show}>${content}</button>
    ${expanded ? html`<div class="printers-filament-popover">${panel.details}</div>` : nothing}
    <span class="printers-filament-sr" aria-live="polite">${expanded ? filamentSummary(slot) : ""}</span>
  </div>`;
}
