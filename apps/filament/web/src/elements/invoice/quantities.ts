import { html, nothing } from "lit";
import { counted } from "../../data/format";
import { type InvoiceLine, money } from "../../data/invoice";
import { countFrom, MAX_SPOOLS, quantityDraft, spoolsUpTo } from "../../invoice/count";
import { spoolsOf, totalOf } from "../../invoice/edits";
import { shared } from "../../invoice/money";
import { identity } from "./lines";
import type { LineScreen } from "./matching";
import { button, card, columns, fields, twoDigits } from "./templates";

const TOO_MANY = `Enter whole numbers from 1, for at most ${MAX_SPOOLS.toLocaleString("en")} spools.`;
type Draft = ReturnType<typeof quantityDraft>;
type QuantityProps = {
  id: string;
  lines: InvoiceLine[];
  pack: string;
  quantity: string;
  onPack: (pack: string) => void;
  onQuantity: (quantity: string) => void;
};

export function checkQuantities({ at, line, original, currency, onApply, onClose }: LineScreen, props: QuantityProps) {
  const multipack = (original.pack ?? 1) > 1;
  const draft = quantityDraft(props.pack, props.quantity);
  const changedSpools = draft ? draft.pack * draft.quantity : 0;
  return columns(
    card(
      `${multipack ? "Multipack" : "Single rolls"} · Line ${twoDigits(at)}`,
      html`
      <p>${identity(line)}</p>
      ${multipack ? stepper(`${props.id}-pack`, "Pack size", props.pack, props.onPack) : nothing}
      ${stepper(`${props.id}-quantity`, "Quantity", props.quantity, props.onQuantity)}
      ${worked(line, draft, currency)}
    `,
    ),
    totals(
      spoolsOf(props.lines) - (line.spools ?? 0) + changedSpools,
      money(totalOf(props.lines), currency),
      draft && (() => onApply(draft)),
      onClose,
    ),
  );
}

function worked(line: InvoiceLine, draft: Draft, currency: string | null) {
  if (!draft) return html`<p>${TOO_MANY}</p>`;
  const spools = draft.pack * draft.quantity;
  const label = counted(spools, "spool", "spools");
  const each = line.gift
    ? `${label} · Gift`
    : `${money(line.total, currency)} net ÷ ${spools} = ${money(shared(line.total, spools), currency)} each`;
  return html`${draft.pack > 1 ? html`<p>${draft.pack} × ${draft.quantity} = ${label}</p>` : nothing}<p>${each}</p>`;
}

function totals(spools: number, total: string, onDone: (() => void) | null, onClose: () => void) {
  return card(
    "Calculated totals",
    html`
    ${fields([
      ["Spools to add", counted(spools, "spool", "spools")],
      ["Net merchandise", total],
    ])}
    <p class="filament-invoice-note">Promotions included. No tax or shipping.</p>
    <p class="filament-invoice-note">Changes apply to this review, not to saved stock.</p>
    <div class="filament-invoice-actions">${button("Done", onDone, "pill primary")}${button("Cancel", onClose, "link")}</div>
  `,
  );
}

type BundleCountProps = {
  id: string;
  value: string;
  onValue: (value: string) => void;
  onCount: (pack: number | null) => void;
};

export function howManySpools({ line, original, currency, onClose }: LineScreen, props: BundleCountProps) {
  const { id, value, onValue, onCount } = props;
  const count = countFrom(value);
  const tooMany = count !== null && spoolsUpTo(count, line.quantity) === null;
  const clear = original.pack === null && line.pack !== null;
  return columns(
    html`<section class="filament-invoice-card" aria-label=${line.name}>
      <p class="filament-invoice-eyebrow">Quantity / ${line.quantity === 1 ? "One pack" : `${line.quantity} packs`}</p>
      <h2 class="filament-invoice-card-title">${line.name}</h2>
      ${fields([["Current count", line.pack === null ? "How many spools?" : counted(line.pack, "spool", "spools")]])}
      <p>Enter the number of rolls in the pack. Reducing the count removes rows from the end.</p>
      ${stepper(`${id}-spools`, "Spools", value, onValue)}
      ${tooMany ? html`<p>${TOO_MANY}</p>` : nothing}
      <div class="filament-invoice-actions">
        ${button("Save count", count !== null && !tooMany ? () => onCount(count) : null, "pill primary")}
        ${clear ? button("Clear count", () => onCount(null), "link") : nothing}
        ${button("Cancel", onClose, "link")}
      </div>
    </section>`,
    card(
      "Price per spool",
      html`<p>${money(line.total, currency)} ÷ the number of spools. Every roll shares the discount.
      Only a line priced at ${money(0, currency)} is a gift.</p>`,
    ),
  );
}

function stepper(id: string, name: string, value: string, onChange: (value: string) => void) {
  const count = countFrom(value);
  const step = (by: number) => onChange(count === null ? "1" : String(Math.max(1, count + by)));
  const input = (event: Event) => {
    if (event.currentTarget instanceof HTMLInputElement) onChange(event.currentTarget.value);
  };
  return html`<div class="filament-invoice-stepper">
    <label for=${id}>${name}</label>
    <div class="filament-invoice-stepper-controls">
      <button type="button" class="filament-invoice-stepper-button" aria-label=${`Decrease ${name}`}
        ?disabled=${count !== null && count <= 1} @click=${() => step(-1)}>−</button>
      <input id=${id} class="filament-invoice-stepper-value" type="number" inputmode="numeric" min="1" step="1"
        .value=${value} aria-invalid=${count === null ? "true" : "false"} @input=${input} @change=${input}>
      <button type="button" class="filament-invoice-stepper-button" aria-label=${`Increase ${name}`} @click=${() => step(1)}>+</button>
    </div>
  </div>`;
}
