import { html } from "lit";
import { counted } from "../../data/format";
import {
  type Differing,
  type Draft,
  filamentName,
  type ImportFilament,
  keyed,
  type Preview,
  put,
} from "../../data/import";
import type { Change } from "./controls";
import { importSwatch } from "./swatch";

const labels: Readonly<Record<string, string>> = {
  hex: "Hex",
  td: "TD",
  material: "Material",
  nozzle_temp: "Nozzle",
  bed_temp: "Bed",
  diameter_mm: "Diameter",
  net_weight_grams: "Net weight",
  empty_spool_weight_grams: "Empty spool weight",
  density: "Density",
};

export function differences(preview: Preview, draft: Draft, change: Change, id: string) {
  const listed = preview.differences.flatMap((difference) => {
    const filament = preview.filaments.find((each) => each.key === difference.filament);
    return filament ? [{ filament, values: difference.values }] : [];
  });
  const spools = listed.reduce((sum, { filament }) => sum + filament.spools, 0);
  return html`
    <section class="filament-import-card" aria-labelledby=${`${id}-differ`}>
      <div class="filament-import-card-title">
        <h2 class="filament-import-card-heading" id=${`${id}-differ`}>Values that differ</h2>
        <small class="filament-import-detail">${counted(listed.length, "filament", "filaments")} · ${counted(spools, "spool", "spools")}</small>
      </div>
      <small class="filament-import-detail">Spools of the same filament disagree on these values. Choose the value for each.
        The most common one is chosen for you; a lone odd value is often a typo.</small>
      ${listed.map(
        ({ filament, values }, index) => html`
        <div class=${index > 0 ? "filament-import-differ filament-import-divided" : "filament-import-differ"}>
          <div class="filament-import-row">
            ${importSwatch(filament)}
            <div class="filament-import-row-name">
              <strong>${filamentName(filament)}</strong>
              <small class="filament-import-detail">${counted(filament.spools, "spool", "spools")} · ${keptAs(filament, draft)}</small>
            </div>
          </div>
          ${values.map((value, field) =>
            valueChoice({ filament, value, draft, change, group: `${id}-differ-${index}-${field}` }),
          )}
        </div>`,
      )}
      <small class="filament-import-detail">Values that only some spools have are kept on those spools. Price, seller and spool
        type are each spool’s own, so they aren’t asked about.</small>
    </section>`;
}

function keptAs(filament: ImportFilament, draft: Draft) {
  const chosen = draft.filaments[filament.key];
  const custom = chosen === "custom" || (chosen === undefined && filament.match.kind !== "matched");
  return custom ? "kept as a custom spool" : "matched to the catalog";
}

type Choice = { filament: ImportFilament; value: Differing; draft: Draft; change: Change; group: string };

function valueChoice({ filament, value, draft, change, group }: Choice) {
  const { key } = filament;
  const fields = draft.differences[key] ?? keyed<number>([]);
  const label = Object.hasOwn(labels, value.field) ? labels[value.field] : value.field;
  const picked = fields[value.field] ?? value.choices.findIndex((choice) => choice.preselected);
  return html`
    <div class="filament-import-value" role="radiogroup" aria-label=${`${label} for ${filamentName(filament)}`}>
      <strong class="filament-import-value-heading">${label}</strong>
      <div class="filament-import-value-options">
        ${value.choices.map(
          (choice, index) => html`
          <label class="filament-import-value-option">
            <input class="filament-import-tick" type="radio" name=${group} .checked=${picked === index}
              @change=${() =>
                change(({ differences }) => ({
                  differences: put(differences, key, put(differences[key] ?? keyed<number>([]), value.field, index)),
                }))} />
            <span class="filament-import-value-text">${choice.value}</span>
            <small class="filament-import-detail">on ${counted(choice.spools, "spool", "spools")}${
              choice.spools === 1 ? ` · code ${choice.source_ids[0]}` : ""
            }</small>
          </label>`,
        )}
      </div>
    </div>`;
}
