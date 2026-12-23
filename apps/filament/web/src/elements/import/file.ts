import { html, nothing } from "lit";
import { counted } from "../../data/format";
import { type Draft, type ImportSource, type Preview, sourceNames } from "../../data/import";
import type { ImportFlow, PickedFile } from "../../import/flow";
import { type Change, checked, fieldValue } from "./controls";

const sources: readonly { source: ImportSource; title: string; detail: string }[] = [
  {
    source: "spoolman",
    title: "Spoolman export",
    detail:
      "The CSV or JSON file from your Spoolman’s address /api/v1/export/spools?allow_archived=true. Spoolman 0.27 or later also brings NFC tag IDs.",
  },
  {
    source: "filament_profiles",
    title: "3D Filament Profiles",
    detail: "The CSV or JSON file from My Spools › Export.",
  },
];

export function fileStep(flow: ImportFlow, id: string) {
  const { state, source, file, change } = flow;
  return html`
    <section class="filament-import-card filament-import-file-card" aria-labelledby=${`${id}-kind`}>
      <h2 class="filament-import-card-heading" id=${`${id}-kind`}>Which kind of file?</h2>
      <div class="filament-import-kinds" role="radiogroup" aria-labelledby=${`${id}-kind`}>
        ${sources.map(
          ({ source: kind, title, detail }) => html`
          <label class="filament-import-kind">
            <span class="filament-import-kind-title">
              <input class="filament-import-tick" type="radio" name=${`${id}-source`} .checked=${source === kind}
                @change=${() => void flow.chooseSource(kind)} />
              ${title}
            </span>
            <small class="filament-import-detail">${detail}</small>
          </label>`,
        )}
      </div>
      <div class="filament-import-file">
        <div class="filament-import-row-name">
          <strong>${file?.name ?? "No file chosen"}</strong>
          <small class="filament-import-detail" role="status" aria-label="File preview">${fileDetail(flow)}</small>
        </div>
        <label class="pill secondary filament-inventory-pill filament-import-file-label">
          ${file ? "Choose another file" : "Choose a file"}
          <input class="filament-inventory-visually-hidden" type="file" accept=".csv,.json" @change=${(
            event: Event,
          ) => {
            if (!(event.target instanceof HTMLInputElement)) return;
            const picked = event.target.files?.[0];
            // Allow retrying the same file after an unreadable file or a failed preview.
            event.target.value = "";
            if (picked) void flow.chooseFile(picked);
          }} />
        </label>
      </div>
    </section>
    ${state.status === "review" ? howItComesIn(state.preview, state.draft, change, id) : nothing}`;
}

function fileDetail(flow: ImportFlow) {
  const { file, source, state } = flow;
  if (state.status === "reading" || state.status === "previewing") return "Reading the file…";
  if (!file) return "The CSV or JSON file you exported.";
  if (!source) return "Choose which kind of file it is.";
  return state.status === "review" ? readDetail(source, state.file, state.preview) : "";
}

function readDetail(source: ImportSource, file: PickedFile, preview: Preview) {
  const format = /^\s*[[{]/.test(file.text) ? "JSON" : "CSV";
  const spools = counted(preview.file.spools, "spool", "spools");
  return `${sourceNames[source]} ${format} · ${spools} · ${counted(preview.file.filaments, "filament", "filaments")}`;
}

function howItComesIn(preview: Preview, draft: Draft, change: Change, id: string) {
  const { prices, used_up: usedUp } = preview.file;
  return html`
    <section class="filament-import-card filament-import-file-card" aria-labelledby=${`${id}-how`}>
      <h2 class="filament-import-card-heading" id=${`${id}-how`}>How it comes in</h2>
      <dl class="filament-import-terms">
        ${
          preview.refills.length
            ? html`
          <div class="filament-import-term">
            <dt class="filament-import-term-name">Refills</dt>
            <dd class="filament-import-term-detail">Spools marked Refill come in as bought as a refill. Their empty-spool weight
              becomes a reusable spool type, which you name on the next step.</dd>
          </div>`
            : nothing
        }
        <div class="filament-import-term">
          <dt class="filament-import-term-name">Locations</dt>
          <dd class="filament-import-term-detail">Spools without a matching place go to Holding. You can choose or create places
            on step 3.</dd>
        </div>
        ${prices.without_currency > 0 ? priceChoice(prices, draft, change) : nothing}
      </dl>
      ${
        usedUp > 0
          ? html`
        <label class="filament-import-check">
          <input class="filament-import-tick" type="checkbox" .checked=${draft.usedUp}
            @change=${(event: Event) => change({ usedUp: checked(event) })} />
          Bring in the ${counted(usedUp, "used-up spool", "used-up spools")} too, as empty, so what you paid and when is kept
        </label>`
          : nothing
      }
    </section>`;
}

const currencies = ["USD", "EUR", "GBP", "CAD", "AUD"];

function priceChoice({ without_currency: without, priced }: Preview["file"]["prices"], draft: Draft, change: Change) {
  const available = currencies.includes(draft.currency) ? currencies : [draft.currency, ...currencies];
  return html`
    <div class="filament-import-term">
      <dt class="filament-import-term-name">Prices</dt>
      <dd class="filament-import-term-detail filament-import-prices">
        ${without} of ${priced} prices have no currency. They are in:
        <select class="filament-import-field" aria-label="Currency" data-import-selection=${draft.currency}
          @change=${(event: Event) => change({ currency: fieldValue(event) })}>
          ${available.map((currency) => html`<option value=${currency}>${currency}</option>`)}
        </select>
      </dd>
    </div>`;
}
