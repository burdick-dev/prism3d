import { html, nothing } from "lit";
import { counted } from "../../data/format";
import { type Draft, type Duplicate, filamentName, type Preview } from "../../data/import";
import { duplicatesShown } from "../../data/import-tally";
import { type Change, checked } from "./controls";

export function duplicates(preview: Preview, draft: Draft, change: Change, id: string) {
  const shown = duplicatesShown(preview, draft);
  if (!shown.length) return nothing;
  const ticked = shown.filter((duplicate) => !draft.skip.includes(duplicate.source_id)).length;
  const tick = (id: string, on: boolean) =>
    change(({ skip }) => ({ skip: on ? skip.filter((skipped) => skipped !== id) : [...skip, id] }));
  return html`
    <section class="filament-import-card filament-import-here" aria-labelledby=${`${id}-duplicates`}>
      <div class="filament-import-card-title">
        <h2 class="filament-import-card-heading" id=${`${id}-duplicates`}>Likely duplicates</h2>
        <small class="filament-import-detail">${counted(ticked, "spool", "spools")} · ticked to import</small>
      </div>
      <p class="filament-import-lead">These look like spools you added by hand: the same color and weight. Untick any that is
        already one of yours, and it is skipped.</p>
      ${shown.map((duplicate) => duplicateRow(duplicate, preview, draft, tick))}
    </section>`;
}

function duplicateRow(duplicate: Duplicate, preview: Preview, draft: Draft, tick: (id: string, on: boolean) => void) {
  const id = duplicate.source_id;
  const filament = preview.filaments.find((each) => each.source_ids.includes(id));
  const name = [filament ? filamentName(filament) : null, `code ${id}`].filter(Boolean).join(" · ");
  return html`
    <div class="filament-import-place">
      <div class="filament-import-row-name">
        <strong>${name}</strong>
        <small class="filament-import-detail">${looksLike(duplicate)}</small>
      </div>
      <label class="filament-import-check">
        <input class="filament-import-tick" type="checkbox" aria-label=${`Import ${name}`} .checked=${!draft.skip.includes(id)}
          @change=${(event: Event) => tick(id, checked(event))} />
        Import
      </label>
    </div>`;
}

function looksLike({ yours }: Duplicate) {
  const [first] = yours;
  if (first && yours.every((spool) => spool.grams === first.grams)) {
    return `Looks like your ${yours.map((spool) => spool.code).join(", ")}: same color, ${first.grams} g`;
  }
  return `Looks like your ${yours.map((spool) => `${spool.code} (${spool.grams} g)`).join(", ")}: same color`;
}
