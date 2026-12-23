import { html, nothing } from "lit";
import { counted, grams } from "../../data/format";
import { type Draft, type Preview, put, weighed } from "../../data/import";
import { refillOf, refillText, typeLabels } from "../../data/import-refills";
import { type Change, fieldValue } from "./controls";

export function refills(preview: Preview, draft: Draft, change: Change, id: string) {
  const weights = weighed(preview);
  if (!weights.length) return nothing;
  const total = weights.reduce((sum, weight) => sum + weight.refills, 0);
  return html`
    <section class="filament-import-card" aria-labelledby=${`${id}-refills`}>
      <div class="filament-import-card-title">
        <h2 class="filament-import-card-heading" id=${`${id}-refills`}>Reusable spool types</h2>
        <small class="filament-import-detail">${counted(total, "refill", "refills")}</small>
      </div>
      <small class="filament-import-detail">These refills came with an empty-spool weight. Name each weight as a reusable spool
        type, or pick a type you already have.</small>
      ${weights.map((weight) => refillRow(weight, draft, change, id))}
    </section>`;
}

function refillRow(weight: ReturnType<typeof weighed>[number], draft: Draft, change: Change, id: string) {
  const { empty_grams: gramsEmpty, reusable_spools: types } = weight;
  const list = `${id}-types-${gramsEmpty}`;
  return html`
    <div class="filament-import-refill">
      <div class="filament-import-refill-name filament-import-row-name">
        <strong>${grams(gramsEmpty)}</strong>
        <small class="filament-import-detail">${counted(weight.refills, "refill", "refills")}</small>
      </div>
      <input class="filament-import-field filament-import-refill-field" aria-label=${`Spool type for ${grams(gramsEmpty)}`}
        placeholder="Name this type" list=${types.length ? list : nothing}
        .value=${refillText(draft.refills[gramsEmpty], types)}
        @input=${(event: Event) =>
          change(({ refills }) => ({
            refills: put(refills, String(gramsEmpty), refillOf(fieldValue(event), types)),
          }))} />
      ${
        types.length
          ? html`<datalist id=${list}>
        ${typeLabels(types).map(({ label }) => html`<option value=${label}></option>`)}
      </datalist>`
          : nothing
      }
    </div>`;
}
