import { html, nothing } from "lit";
import { type HeldBack, sheetNotes } from "../data/errata";
import { heldBackList, marks } from "./errata";
import { groups, propertyName, type Row, reading, resultsFrom, type SheetFilament } from "./measurements";

export { groups, propertyName, reading, resultsFrom } from "./measurements";

const NO_HELD_BACK: HeldBack = { notes: [], unplaced: [] };

export function datasheet(filament: SheetFilament, scope: string, id: string, held = NO_HELD_BACK) {
  const { mechanical, thermal, other } = groups(filament.datasheet, sheetNotes(held));
  const sheets = [
    { label: "Data sheet", url: filament.data_sheet_url },
    { label: "Safety sheet", url: filament.safety_sheet_url },
  ].filter((sheet): sheet is { label: string; url: string } => sheet.url !== null);
  const tables = mechanical.length + thermal.length + other.length > 0;
  if (!tables && !sheets.length && !held.notes.length && !held.unplaced.length) return nothing;
  const from = resultsFrom(filament);
  return html`<section class=${`filament-panel datasheet ${scope}-panel ${scope}-datasheet`} aria-labelledby=${id}>
    <header class=${`datasheet-head ${scope}-datasheet-head`}>
      <h2 id=${id} class=${`${scope}-panel-title ${scope}-datasheet-title`}>Datasheet</h2>
      ${from ? html`<p class=${`${scope}-datasheet-source`}>${from}</p>` : nothing}
      ${sheets.map((sheet) => html`<a class="pill secondary" href=${sheet.url} rel="noreferrer" target="_blank">${sheet.label}</a>`)}
    </header>
    ${
      tables
        ? html`<div class=${`datasheet-groups ${scope}-datasheet-groups`}>
      ${mechanicalTable(mechanical, scope, id)}
      ${table("Thermal", thermal, scope, id)}
      ${table("Other", other, scope, id)}
    </div>`
        : nothing
    }
    ${heldBackList(held, scope, id)}
  </section>`;
}

function mechanicalTable(rows: readonly Row[], scope: string, id: string) {
  if (!rows.length) return nothing;
  return html`<table class=${`mechanical ${scope}-datasheet-table ${scope}-datasheet-mechanical`}>
    <thead><tr>
      <th class=${`${scope}-datasheet-column`} scope="col">Mechanical</th>
      <th class=${`${scope}-datasheet-column ${scope}-datasheet-direction`} scope="col">X-Y</th>
      <th class=${`${scope}-datasheet-column ${scope}-datasheet-direction`} scope="col">Z</th>
    </tr></thead>
    <tbody>${rows.map(
      (row) => html`<tr class=${`${scope}-datasheet-row`}>
      ${rowName(row, scope, id)}
      <td class=${`${scope}-datasheet-cell`}>${reading(row.xy)}${marks(row.notes.xy, scope, id, "xy")}</td>
      <td class=${`${scope}-datasheet-cell`}>${reading(row.z)}${marks(row.notes.z, scope, id, "z")}</td>
    </tr>`,
    )}</tbody>
  </table>`;
}

function table(title: string, rows: readonly Row[], scope: string, id: string) {
  if (!rows.length) return nothing;
  return html`<table class=${`${scope}-datasheet-table`}>
    <thead><tr><th class=${`${scope}-datasheet-column`} scope="col" colspan="2">${title}</th></tr></thead>
    <tbody>${rows.map(
      (row) => html`<tr class=${`${scope}-datasheet-row`}>
      ${rowName(row, scope, id)}
      <td class=${`${scope}-datasheet-cell`}>
        ${reading(row.value)}${marks([...(row.notes.xy ?? []), ...(row.notes.z ?? [])], scope, id, "value")}
      </td>
    </tr>`,
    )}</tbody>
  </table>`;
}

const rowName = (row: Row, scope: string, id: string) =>
  html`<th class=${`${scope}-datasheet-property`} scope="row">${propertyName(row.property)}${marks(row.notes.name, scope, id, "name")}</th>`;
