import { html, nothing } from "lit";
import type { Color, Filament } from "../data/catalog";
import { weight } from "../data/format";
import { type BoughtAs, HOLDING } from "../data/spools";
import { capabilities } from "../host";
import { link } from "../link";
import { materialName } from "../material";
import { swatch } from "../swatch";
import { emptySpool, type Form, type Sized, sizesOf, withBoughtAs, withSize } from "./form";

export type Editing = { form: Form; setForm: (change: (form: Form) => Form) => void; invalid?: keyof Form | undefined };

type FieldProps = {
  value: string;
  onInput?: (value: string) => void;
  inputMode?: "numeric" | "decimal";
  placeholder?: string;
  type?: "date";
  readOnly?: boolean;
  wide?: boolean;
  invalid?: boolean;
};

export function field(label: string, props: FieldProps) {
  return html`<label class=${props.wide ? "filament-add-spool-field filament-add-spool-wide" : "filament-add-spool-field"}>
    <span class="filament-add-spool-field-name">${label}</span>
    <input class="filament-add-spool-input" .value=${props.value} inputmode=${props.inputMode ?? nothing}
      placeholder=${props.placeholder ?? nothing} type=${props.type ?? "text"} ?readonly=${props.readOnly ?? false}
      aria-invalid=${props.invalid ? "true" : nothing}
      @input=${(event: Event) => {
        if (event.target instanceof HTMLInputElement) props.onInput?.(event.target.value);
      }}>
  </label>`;
}

export function filamentCard(filament: Filament, color: Color, change?: string) {
  const meta = [`${filament.brand.name} ${filament.name}`, materialName(filament.material)];
  if (filament.diameters.length) meta.push(`${filament.diameters.join(" / ")} mm`);
  return html`<section class="filament-add-spool-card filament-add-spool-color" aria-label="Filament">
    ${swatch({ hex: color.hex, hexes: color.hexes, size: 40 })}
    <div class="filament-add-spool-color-name"><p>${color.name}</p><p class="filament-add-spool-hint">${meta.join(" · ")}</p></div>
    ${link(change ?? `/filament/catalog/${encodeURIComponent(filament.id)}`, "Change", { className: "filament-add-spool-change" })}
  </section>`;
}

const boughtAs: readonly { value: BoughtAs; label: string }[] = [
  { value: "spool", label: "Spool" },
  { value: "cardboard", label: "Cardboard spool" },
  { value: "refill", label: "Refill" },
];

function chip(on: boolean, choose: () => void, label: string) {
  return html`<button type="button" class="chip filament-inventory-chip" aria-pressed=${on} @click=${choose}>${label}</button>`;
}

export function sizeCard({
  color,
  form,
  setForm,
  source = "the catalog",
}: Editing & { color: Sized; source?: string }) {
  const sizes = sizesOf(color);
  const empty = emptySpool(form, color);
  const differentDiameters = sizes.some((size) => size.diameter !== sizes[0]?.diameter);
  return html`<section class="filament-add-spool-card" aria-label="Size">
    <h2 class="filament-add-spool-title">Size</h2>
    ${
      sizes.length
        ? html`<div class="filament-add-spool-chips" role="group" aria-label="Size">
        ${sizes.map((size, index) =>
          chip(
            form.size === index,
            () => setForm((current) => withSize(current, color, index)),
            differentDiameters ? `${weight(size.weight)} · ${size.diameter} mm` : weight(size.weight),
          ),
        )}
      </div>`
        : nothing
    }
    <div class="filament-add-spool-chips" role="group" aria-label="Purchased as">
      <span>Purchased as</span>
      ${boughtAs.map(({ value, label }) => chip(form.boughtAs === value, () => setForm((current) => withBoughtAs(current, color, value)), label))}
    </div>
    ${
      empty === null
        ? nothing
        : html`<p class="filament-add-spool-hint" role="status" aria-label="Catalog empty spool weight">
      Empty spool ${weight(empty)}, from ${source}. Change it if yours differs.
    </p>`
    }
  </section>`;
}

type TextField = "count" | "remaining" | "starting" | "seller" | "orderNumber" | "price" | "bought" | "lot" | "nfc";

function bind({ form, setForm, invalid }: Editing, key: TextField) {
  return {
    value: form[key],
    onInput: (value: string) => setForm((current) => ({ ...current, [key]: value })),
    invalid: invalid === key,
  };
}

export function thisSpoolCard(edit: Editing, place?: string) {
  const { form } = edit;
  return html`<section class="filament-add-spool-card" aria-label="This spool">
    <h2 class="filament-add-spool-title">This spool</h2>
    <div class="filament-add-spool-fields">
      ${
        place === undefined
          ? field("How many", { ...bind(edit, "count"), inputMode: "numeric", readOnly: form.rfid !== null })
          : field("Remaining now", { ...bind(edit, "remaining"), inputMode: "decimal" })
      }
      ${field("Starting weight", { ...bind(edit, "starting"), inputMode: "decimal" })}
      ${field("Place", { value: place ?? form.pickedSlot ?? HOLDING, wide: true, readOnly: true })}
      ${field("Purchased from", bind(edit, "seller"))}
      ${field("Purchase order number", bind(edit, "orderNumber"))}
      ${field("Price", { ...bind(edit, "price"), inputMode: "decimal" })}
      ${field("Purchased on", { ...bind(edit, "bought"), type: "date" })}
      ${field("Lot", { ...bind(edit, "lot"), placeholder: "Optional" })}
    </div>
  </section>`;
}

export function tagsCard(edit: Editing, onPickTag?: () => void) {
  const { printers } = capabilities();
  return html`<section class="filament-add-spool-card" aria-label="Tags">
    <h2 class="filament-add-spool-title">Tags</h2>
    <div class="filament-add-spool-fields">
      ${field("NFC tag", { ...bind(edit, "nfc"), placeholder: "Type its ID" })}
      ${printers ? field("RFID tag", { value: edit.form.rfid?.value ?? "None", readOnly: true }) : nothing}
    </div>
    ${
      printers && onPickTag
        ? html`<button type="button" class="filament-add-spool-tag-pick" @click=${onPickTag}>Use a tag from an AMS…</button>`
        : nothing
    }
    <p class="filament-add-spool-hint">The QR label is added for you. A USB NFC reader that types the tag ID works in this field too.</p>
  </section>`;
}
