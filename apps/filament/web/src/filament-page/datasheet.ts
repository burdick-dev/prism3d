import { html, nothing } from "lit";
import type { Measurement } from "../data/catalog";
import { type HeldBack, type Note, sheetNotes } from "../data/errata";
import { NONE } from "../data/format";
import { heldBackList, marks } from "./errata";
import {
  groups,
  hasPrintedColumns,
  measurementValue,
  propertyName,
  type Row,
  resultsFrom,
  type SheetFilament,
  specimenOf,
} from "./measurements";
import { type Reference, typeReferences } from "./type-references";

export { groups, propertyName, reading, resultsFrom } from "./measurements";

const NO_HELD_BACK: HeldBack = { notes: [], unplaced: [] };

type SheetOptions = { held?: HeldBack; references?: readonly Reference[] };

function sheetLinks(filament: SheetFilament) {
  return [
    { label: "Data sheet", url: filament.data_sheet_url },
    { label: "Safety sheet", url: filament.safety_sheet_url },
  ].filter((sheet): sheet is { label: string; url: string } => sheet.url !== null);
}

export function datasheet(
  filament: SheetFilament,
  scope: string,
  id: string,
  { held = NO_HELD_BACK, references = [] }: SheetOptions = {},
) {
  const sheets = sheetLinks(filament);
  const hasContent = [filament.datasheet, sheets, held.notes, held.unplaced, references].some((items) => items.length);
  if (!hasContent) return nothing;
  const from = resultsFrom(filament);
  return html`<section class=${`filament-panel datasheet ${scope}-panel ${scope}-datasheet`} aria-labelledby=${id}>
    <header class=${`datasheet-head ${scope}-datasheet-head`}>
      <h2 id=${id} class=${`${scope}-panel-title ${scope}-datasheet-title`}>Datasheet</h2>
      ${from ? html`<p class=${`${scope}-datasheet-source`}>${from}</p>` : nothing}
      ${sheets.map((sheet) => html`<a class="external-link" href=${sheet.url} rel="noreferrer" target="_blank">${sheet.label} <span aria-hidden="true">↗</span></a>`)}
    </header>
    ${
      references.length && !from && filament.data_sheet_url === null
        ? html`<p class=${`${scope}-datasheet-no-sheet`}>No maker data sheet is available in the catalog.</p>`
        : nothing
    }
    ${resultTables(groups(filament.datasheet, sheetNotes(held)), scope, id)}
    ${heldBackList(held, scope, id)}
    ${typeReferences(references, scope, `${id}-references`)}
  </section>`;
}

function resultTables({ mechanical, thermal, other }: ReturnType<typeof groups>, scope: string, id: string) {
  if (mechanical.length + thermal.length + other.length === 0) return nothing;
  return html`<div class=${`datasheet-groups ${scope}-datasheet-groups`}>
    ${mechanicalTable(mechanical, scope, id)}
    ${table("Thermal", thermal, scope, id)}
    ${table("Other", other, scope, id)}
  </div>`;
}

const specimens = {
  printed: "Printed · direction not stated",
  moulded: "Molded",
  annealed: "Annealed",
  unspecified: "Specimen not stated",
};

function cell(results: readonly Measurement[], notes: readonly Note[], scope: string, id: string, column: string) {
  const readings = results.map((result) => {
    const specimen = column === "other" ? specimenOf(result) : null;
    return html`<span class=${`${scope}-datasheet-reading`} data-specimen=${specimen ?? nothing}>
      <span>${measurementValue(result)}</span>${
        specimen ? html`<small class=${`${scope}-datasheet-specimen`}>${specimens[specimen]}</small>` : nothing
      }
    </span>`;
  });
  return html`<td class=${`${scope}-datasheet-cell`}>${readings.length ? readings : NONE}${marks(notes, scope, id, column)}</td>`;
}

const directionalNotes = (row: Row) => [...(row.notes.xy ?? []), ...(row.notes.z ?? [])];

type Column = { key: keyof Row["results"]; label: string };

function mechanicalColumns(rows: readonly Row[]): Column[] {
  const columns: Column[] = [];
  if (rows.some(hasPrintedColumns)) columns.push({ key: "xy", label: "Printed X–Y" }, { key: "z", label: "Printed Z" });
  if (!columns.length || rows.some((row) => row.results.other.length)) columns.push({ key: "other", label: "Other" });
  return columns;
}

function notesFor(row: Row, column: Column["key"]): readonly Note[] {
  const printed = hasPrintedColumns(row);
  if (column === "other") return printed ? [] : directionalNotes(row);
  return printed ? (row.notes[column] ?? []) : [];
}

function mechanicalTable(rows: readonly Row[], scope: string, id: string) {
  if (!rows.length) return nothing;
  const columns = mechanicalColumns(rows);
  return html`<table class=${`mechanical ${scope}-datasheet-table ${scope}-datasheet-mechanical`}>
    <thead><tr>
      <th class=${`${scope}-datasheet-column`} scope="col">Mechanical</th>
      ${columns.map(({ label }) => html`<th class=${`${scope}-datasheet-column ${scope}-datasheet-direction`} scope="col">${label}</th>`)}
    </tr></thead>
    <tbody>${rows.map(
      (row) => html`<tr class=${`${scope}-datasheet-row`}>
      ${rowName(row, scope, id)}
      ${columns.map(({ key }) => cell(row.results[key], notesFor(row, key), scope, id, key))}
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
      ${cell(row.results.other, directionalNotes(row), scope, id, "other")}
    </tr>`,
    )}</tbody>
  </table>`;
}

const rowName = (row: Row, scope: string, id: string) =>
  html`<th class=${`${scope}-datasheet-property`} scope="row">${propertyName(row.property)}${marks(row.notes.name, scope, id, "name")}</th>`;
