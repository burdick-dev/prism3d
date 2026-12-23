import { html, nothing } from "lit";
import type { Grid } from "../data/spots";
import { chip } from "./markup";

type Numbers = {
  label: string;
  count: number;
  chosen: number | null;
  onChoose: (value: number | null) => void;
  scope: string;
};

function numbers({ label, count, chosen, onChoose, scope }: Numbers) {
  return html`<div class="move-spot-numbers ${scope}-move-spot-numbers" role="group" aria-label=${label}>
    <span class=${`${scope}-spot-label`}>${label}</span>
    ${Array.from({ length: count }, (_, index) => index + 1).map((value) =>
      chip(value, chosen === value, () => onChoose(chosen === value ? null : value), scope),
    )}
  </div>`;
}

type GridChoice = {
  name: string;
  grid: Grid;
  column: number | null;
  row: number | null;
  note: string | null;
  onColumn: (column: number | null) => void;
  onRow: (row: number | null) => void;
  scope?: string;
};

export function spotPicker({
  name,
  grid,
  column,
  row,
  note,
  onColumn,
  onRow,
  scope = "filament-spool-detail",
}: GridChoice) {
  return html`<section class="move-spot ${scope}-move-spot" aria-label=${`Spot in ${name}`}>
    <h3 class=${`${scope}-spot-title`}>Spot in ${name}</h3>
    ${grid.columns > 1 ? numbers({ label: "Column", count: grid.columns, chosen: column, onChoose: onColumn, scope }) : nothing}
    ${numbers({ label: "Row", count: grid.rows, chosen: row, onChoose: onRow, scope })}
    ${note ? html`<p class=${`${scope}-note`}>${note}</p>` : nothing}
  </section>`;
}

type Position = {
  name: string;
  count: number;
  position: number | null;
  onPosition: (position: number | null) => void;
  scope?: string;
};

export function positionPicker({ name, count, position, onPosition, scope = "filament-spool-detail" }: Position) {
  return html`<section class="move-spot ${scope}-move-spot" aria-label=${`Position in ${name}`}>
    <h3 class=${`${scope}-spot-title`}>Position in ${name}</h3>
    ${numbers({ label: "Position", count, chosen: position, onChoose: onPosition, scope })}
    <p class=${`${scope}-note`}>A spool in an AMS position is usually placed by the printer when it reads the spool's RFID tag.</p>
  </section>`;
}
