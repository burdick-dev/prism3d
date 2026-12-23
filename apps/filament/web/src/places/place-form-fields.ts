import { html, nothing } from "lit";
import type { PlaceCard, PlaceForm, StoredKind } from "../data/places";
import { type Grid, gridOf } from "../data/spots";

export type Editable = Pick<PlaceCard, "code" | "name" | "kind" | "columns" | "rows" | "dehumidifier">;
export type Refusal = { code?: "not_whole" | "too_few"; error: string };
type GridDraft = { enabled: boolean; columns: string; rows: string };
export type Draft = { name: string; kind: StoredKind; grid: GridDraft; dehumidifier: boolean };

const KINDS: readonly [StoredKind, string][] = [
  ["shelf", "Shelf"],
  ["cabinet", "Cabinet"],
  ["dryer", "Dryer"],
];

export function draftFor(place: Editable | null): Draft {
  const grid = place && gridOf(place);
  const kind = place?.kind === "cabinet" || place?.kind === "dryer" ? place.kind : "shelf";
  return {
    name: place?.name ?? "",
    kind,
    grid: { enabled: grid !== null, columns: String(grid?.columns ?? 2), rows: String(grid?.rows ?? 2) },
    dehumidifier: place?.dehumidifier ?? false,
  };
}

function whole(text: string): number | null {
  const number = /^\d+$/.test(text.trim()) ? Number(text) : Number.NaN;
  return Number.isSafeInteger(number) ? number : null;
}

function checkedGrid(grid: GridDraft): Grid | Refusal {
  if (!grid.enabled) return { columns: 1, rows: 1 };
  const columns = whole(grid.columns);
  const rows = whole(grid.rows);
  if (columns === null || rows === null)
    return { code: "not_whole", error: "Enter the columns and rows as whole numbers." };
  return (
    gridOf({ columns, rows }) ?? {
      code: "too_few",
      error: "Choose at least two spots or turn off columns and rows.",
    }
  );
}

export function formOf({ name, kind, grid, dehumidifier }: Draft, place: Editable | null): PlaceForm | Refusal {
  if (place?.kind === "ams") return { name };
  const form: PlaceForm = { name, kind: place === null ? kind : undefined };
  if (kind === "dryer") return form;
  const dimensions = checkedGrid(grid);
  if ("error" in dimensions) return dimensions;
  return { ...form, ...dimensions, dehumidifier: kind === "cabinet" ? dehumidifier : undefined };
}

export function kindFields(kind: StoredKind, change: (kind: StoredKind) => void, scope: string) {
  return html`<div class="${scope}-place-fields spool-reason" role="group" aria-label="Kind"><span>Kind</span>
    ${KINDS.map(
      ([
        value,
        label,
      ]) => html`<button type="button" class="${scope}-place-kind filament-inventory-chip chip${kind === value ? " on" : ""}"
      aria-pressed=${kind === value ? "true" : "false"} @click=${() => change(value)}>${label}</button>`,
    )}
  </div>`;
}

export function checked(event: Event) {
  return event.target instanceof HTMLInputElement && event.target.checked;
}

export function inputValue(event: Event) {
  return event.target instanceof HTMLInputElement ? event.target.value : "";
}

export function gridFields(grid: GridDraft, change: (grid: GridDraft) => void, scope: string) {
  return html`<label class="${scope}-place-check place-check">
    <input type="checkbox" class=${`${scope}-place-checkbox`} .checked=${grid.enabled} @change=${(event: Event) => change({ ...grid, enabled: checked(event) })} />
    Divide into columns and rows
  </label>
  ${
    grid.enabled
      ? html`<div class="${scope}-place-fields spool-form-row">
    <label class=${`${scope}-field`}><span>Columns</span><input class=${`${scope}-input`} inputmode="numeric" .value=${grid.columns}
      @input=${(event: Event) => change({ ...grid, columns: inputValue(event) })} /></label>
    <label class=${`${scope}-field`}><span>Rows</span><input class=${`${scope}-input`} inputmode="numeric" .value=${grid.rows}
      @input=${(event: Event) => change({ ...grid, rows: inputValue(event) })} /></label>
  </div>
  <p class="${scope}-note spool-note">
    Columns stand side by side, like bookcases, and each has rows. You can’t remove a spot where a spool sits or has its home.
  </p>`
      : nothing
  }`;
}
