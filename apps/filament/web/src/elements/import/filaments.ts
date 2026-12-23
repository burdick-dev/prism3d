import { html, nothing } from "lit";
import { counted } from "../../data/format";
import {
  colorName,
  type Draft,
  filamentName,
  type ImportFilament,
  type Match,
  type Preview,
  put,
} from "../../data/import";
import { productName } from "../../frame";
import { type Change, fieldValue } from "./controls";
import { differences } from "./differences";
import { refills } from "./refills";
import { importSwatch } from "./swatch";

type Asked = Exclude<Match["kind"], "matched">;
type Filter = Asked | null;

export type FilamentView = {
  readonly filter: Filter;
  readonly all: boolean;
  readonly select: (filter: Filter) => void;
  readonly showAll: () => void;
};

const first = 5;
const filters: readonly { kind: Filter; label: string }[] = [
  { kind: null, label: "All" },
  { kind: "choose", label: "Choose a match" },
  { kind: "filament_only", label: "Color not in the catalog" },
  { kind: "not_in_catalog", label: "Not in the catalog" },
];

export function filamentsStep(preview: Preview, draft: Draft, change: Change, view: FilamentView, id: string) {
  const asked = preview.filaments.filter((filament) => filament.match.kind !== "matched");
  return html`
    ${asked.length ? toCheck(asked, draft, change, view, id) : nothing}
    ${preview.differences.length ? differences(preview, draft, change, id) : nothing}
    ${refills(preview, draft, change, id)}`;
}

function toCheck(asked: readonly ImportFilament[], draft: Draft, change: Change, view: FilamentView, id: string) {
  const shown = view.filter === null ? asked : asked.filter((filament) => filament.match.kind === view.filter);
  const total = asked.reduce((sum, filament) => sum + filament.spools, 0);
  const choose = (key: string, choice: string) =>
    change(({ filaments }) => ({ filaments: put(filaments, key, choice) }));
  return html`
    <section class="filament-import-card filament-import-filament-list" aria-labelledby=${`${id}-check`}>
      <div class="filament-import-card-title">
        <h2 class="filament-import-card-heading" id=${`${id}-check`}>Filaments to check</h2>
        <small class="filament-import-detail">${counted(asked.length, "filament", "filaments")} · ${counted(total, "spool", "spools")}</small>
      </div>
      <div class="filament-import-chips" role="group" aria-label="Show">
        ${filters.map(
          ({ kind, label }) => html`
          <button type="button" class=${view.filter === kind ? "chip filament-import-chip on" : "chip filament-import-chip"}
            aria-pressed=${view.filter === kind} @click=${() => view.select(kind)}>${label}</button>`,
        )}
      </div>
      <ul class="filament-import-rows">
        ${(view.all ? shown : shown.slice(0, first)).map((filament) => filamentRow(filament, draft, choose))}
      </ul>
      <div class="filament-import-foot">
        <small class="filament-import-detail">A custom spool keeps what the file says, and starts from the catalog filament when
          there is one. When the catalog gains its color, ${productName()} suggests linking it.</small>
        ${
          !view.all && shown.length > first
            ? html`
          <button type="button" class="filament-import-link" @click=${view.showAll}>Show all ${shown.length} →</button>`
            : nothing
        }
      </div>
    </section>`;
}

function why(match: Match) {
  if (match.kind === "choose") return `${counted(match.colors.length, "close match", "close matches")} in the catalog`;
  if (match.kind === "filament_only") return "the filament is in the catalog, this color isn’t";
  return "not in the catalog";
}

function filamentRow(filament: ImportFilament, draft: Draft, choose: (key: string, choice: string) => void) {
  const name = filamentName(filament);
  const colors = filament.match.kind === "choose" ? filament.match.colors : [];
  const picked = draft.filaments[filament.key] ?? (colors.length > 0 ? "" : "custom");
  return html`
    <li class="filament-import-row filament-import-filament-row">
      ${importSwatch(filament)}
      <div class="filament-import-row-name">
        <strong>${name}</strong>
        <small class="filament-import-detail">${counted(filament.spools, "spool", "spools")} · ${why(filament.match)}</small>
      </div>
      <select class="filament-import-field filament-import-filament-field" aria-label=${`Choice for ${name}`}
        data-import-selection=${picked}
        @change=${(event: Event) => choose(filament.key, fieldValue(event))}>
        ${colors.length ? html`<option value="" disabled>Choose a match</option>` : nothing}
        ${colors.map(
          (color) => html`
          <option value=${color.id}>${colorName(color)}</option>`,
        )}
        <option value="custom">Keep as a custom spool</option>
        <option value="skip">Don’t import</option>
      </select>
    </li>`;
}
