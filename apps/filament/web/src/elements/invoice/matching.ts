import { html, nothing } from "lit";
import type { Filament } from "../../data/catalog";
import { counted } from "../../data/format";
import { type InvoiceColor, type InvoiceLine, money } from "../../data/invoice";
import { candidatesOf, colorName, colorOnly, type Edit, isFilament, TO_BE_CHOSEN } from "../../invoice/edits";
import { swatch } from "../../swatch";
import { identity } from "./lines";
import { button, card, columns, fields, twoDigits } from "./templates";

export type LineScreen = {
  at: number;
  line: InvoiceLine;
  original: InvoiceLine;
  currency: string | null;
  onApply: (edit: Edit) => void;
  onClose: () => void;
};

export function filamentColors(filament: Filament): InvoiceColor[] {
  return filament.colors.map((color) => ({
    id: color.id,
    filament_id: filament.id,
    brand: filament.brand.name,
    filament: filament.name,
    material: filament.material,
    color: color.name,
    hex: color.hex,
  }));
}

type Options = {
  colors: InvoiceColor[] | null;
  failed: boolean;
  retry: () => void;
};

export function chooseFilament({ at, line, original, onApply, onClose }: LineScreen, options: Options) {
  const canDefer = original.match.kind !== "matched";
  const colors = canDefer ? candidatesOf(original) : options.colors;
  return columns(
    card(
      `Line ${twoDigits(at)} · Match`,
      html`
      ${matchOptions(colors, options.failed, options.retry, (color) => onApply({ color }))}
      ${screenActions(canDefer ? () => onApply({ color: null }) : null, onClose)}
    `,
    ),
    card(
      "Selected line",
      html`<strong>${identity(line)}</strong>
      <p class="filament-invoice-note">Choose a catalog result to apply it. Matching does not change the line total or unit count.</p>`,
    ),
  );
}

function matchOptions(
  colors: InvoiceColor[] | null,
  failed: boolean,
  retry: () => void,
  onChoose: (color: InvoiceColor) => void,
) {
  return html`
    ${
      failed
        ? html`
      <p role="alert" data-error="catalog">The catalog couldn’t be read. Cancel, then try again.</p>
      ${button("Retry catalog", retry, "link")}
    `
        : nothing
    }
    ${colors === null ? (failed ? nothing : html`<p role="status">Reading catalog…</p>`) : colorMatches(colors, onChoose)}
  `;
}

function colorMatches(colors: InvoiceColor[], onChoose: (color: InvoiceColor) => void) {
  if (colors.length === 0) return html`<p class="filament-invoice-note">The catalog has no likely match.</p>`;
  return colorOptions(colors, colorName, onChoose, "Use this match");
}

function colorOptions(
  colors: readonly InvoiceColor[],
  name: (color: InvoiceColor) => string,
  onChoose: (color: InvoiceColor) => void,
  hint?: string,
) {
  return html`<ul class="filament-invoice-options">
    ${colors.map(
      (color) => html`<li><button type="button" class="filament-invoice-option" @click=${() => onChoose(color)}>
      ${swatch({ hex: color.hex, size: hint ? 40 : 24 })}
      <span class="filament-invoice-identity"><strong>${name(color)}</strong>
        ${hint ? html`<span class="filament-invoice-note">${hint}</span>` : nothing}</span>
    </button></li>`,
    )}
  </ul>`;
}

function screenActions(later: (() => void) | null, onClose: () => void) {
  return html`<div class="filament-invoice-actions">${later ? button("Choose later", later) : nothing}${button("Cancel", onClose, "link")}</div>`;
}

export function changeKind({ at, line, currency, onApply, onClose }: LineScreen) {
  const included = isFilament(line);
  const spools = counted((line.pack ?? 1) * line.quantity, "unmatched spool", "unmatched spools");
  return columns(
    html`<section class="filament-invoice-card" aria-label=${line.name}>
      <p class="filament-invoice-eyebrow">Line ${twoDigits(at)} / ${line.quantity} × ${money(line.total / line.quantity, currency)}</p>
      <h2 class="filament-invoice-card-title">${line.name}</h2>
      <p>${
        included
          ? "This line is added as filament. Leave it out if it is not a spool."
          : "Not filament is excluded. Turn the line on if the reader classified an actual spool incorrectly."
      }</p>
      <div class="filament-invoice-actions">
        ${button("Treat as filament", () => onApply({ filament: true }))}
        ${button("Not filament", () => onApply({ filament: false }))}
        ${button("Cancel", onClose, "link")}
      </div>
    </section>`,
    card(
      included ? "If excluded" : "If included",
      html`<p>${
        included
          ? "Nothing is added, and its price leaves the total."
          : `${spools} · ${money(line.total, currency)}. You can choose its filament after import.`
      }</p>`,
    ),
  );
}

type ColorProps = Pick<LineScreen, "line" | "currency" | "onClose"> & {
  spot: number;
  current: InvoiceColor | null;
  onColor: (color: InvoiceColor | null) => void;
};

function productOf(color: InvoiceColor): string {
  return color.filament.startsWith(color.brand) ? color.filament : `${color.brand} ${color.filament}`;
}

export function chooseColor({ line, currency, spot, current, onColor, onClose }: ColorProps) {
  const colors = line.match.kind === "bundle" ? line.match.candidates : [];
  const product = colors[0] ? productOf(colors[0]) : line.name;
  const title = `Spool ${spot + 1} · ${product}`;
  return columns(
    html`<section class="filament-invoice-card" aria-label=${title}>
      <p class="filament-invoice-eyebrow">Catalog / ${colors[0]?.material ?? "Bundle"}</p>
      <h2 class="filament-invoice-card-title">${title}</h2>
      <p class="filament-invoice-note">${
        colors.length
          ? `Only ${product} colors are shown. This changes one roll, not its price.`
          : "The catalog doesn’t know this bundle’s filament. Choose its color later on the spool page."
      }</p>
      ${colorOptions(colors, colorOnly, onColor)}
      ${screenActions(() => onColor(null), onClose)}
    </section>`,
    card(
      "Selected spool",
      html`
      ${fields([
        ["Color", current ? colorOnly(current) : TO_BE_CHOSEN],
        ["Price", line.price_each === null ? null : money(line.price_each, currency)],
      ])}
      <p class="filament-invoice-note">A roll without a color is added with filament to be chosen.</p>
    `,
    ),
  );
}
