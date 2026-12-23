import { html, nothing } from "lit";
import { counted, weight } from "../../data/format";
import { type InvoiceLine, money } from "../../data/invoice";
import { capabilities } from "../../host";
import { colorAt, colorName, colorOnly, type Edit, TO_BE_CHOSEN } from "../../invoice/edits";
import { swatch } from "../../swatch";
import { button, fields, twoDigits } from "./templates";

export type Screen =
  | { kind: "match" | "counts" | "line-kind" | "bundle-count"; at: number }
  | { kind: "color"; at: number; spot: number };

type LineProps = { at: number; line: InvoiceLine; currency: string | null; onScreen: (screen: Screen) => void };
type Action = [string, "match" | "counts" | "line-kind", string];

const lineActions: Record<InvoiceLine["match"]["kind"], readonly Action[]> = {
  matched: [
    ["Change match", "match", "pill secondary"],
    ["Edit count", "counts", "pill secondary"],
  ],
  unmatched: [
    ["Choose filament", "match", "pill secondary"],
    ["Edit count", "counts", "link"],
    ["Change line kind", "line-kind", "link"],
  ],
  not_filament: [["Change line kind", "line-kind", "link"]],
  bundle: [],
};

export function identity(line: InvoiceLine): string {
  if (line.match.kind === "matched") return colorName(line.match.color);
  return line.match.kind === "not_filament" ? line.name : TO_BE_CHOSEN;
}

const boughtAs = { refill: "Refill", spool: "Spool" };

function detail(line: InvoiceLine): string {
  const { match } = line;
  if (match.kind === "not_filament") return line.detail ?? "Not added";
  if (match.kind !== "matched") {
    return `${line.name} · Unmatched${capabilities().printers ? " · AMS will skip until chosen" : ""}`;
  }
  return [
    match.color.filament,
    line.code,
    line.bought_as && boughtAs[line.bought_as],
    line.net_grams && weight(line.net_grams),
  ]
    .filter(Boolean)
    .join(" · ");
}

function eyebrow(line: InvoiceLine): string {
  if (line.match.kind === "matched") return "Matched";
  if (line.match.kind === "not_filament") return "Not filament";
  return [line.color, line.net_grams && weight(line.net_grams)].filter(Boolean).join(" · ") || "Unmatched";
}

function countText(line: InvoiceLine, currency: string | null): string {
  if (line.match.kind === "not_filament") {
    return `${line.quantity} × ${money(line.total / line.quantity, currency)} · Excluded from import`;
  }
  const added = counted(line.spools ?? 0, "spool", "spools");
  const count =
    line.pack !== null && line.pack > 1
      ? `${line.pack} per pack × ${counted(line.quantity, "pack", "packs")} = ${added}`
      : added;
  const each = line.gift ? "Gift" : `${money(line.price_each ?? 0, currency)} per spool`;
  return `${count} · ${money(line.total, currency)} net · ${each}`;
}

export function lineCard({ at, line, currency, onScreen }: LineProps) {
  const { match } = line;
  return html`<article class="filament-invoice-line" data-kind=${match.kind} aria-label=${`Line ${twoDigits(at)}`}>
    <p class="filament-invoice-eyebrow">${twoDigits(at)} / ${eyebrow(line)}</p>
    <div class="filament-invoice-line-body" data-kind=${match.kind}>
      ${
        match.kind === "matched"
          ? swatch({ hex: match.color.hex, size: 54 })
          : html`<span class="filament-invoice-swatch-unknown" aria-hidden="true"></span>`
      }
      <div class="filament-invoice-identity"><strong>${identity(line)}</strong><span class="filament-invoice-note">${detail(line)}</span></div>
    </div>
    <p class="filament-invoice-note">${countText(line, currency)}</p>
    <div class="filament-invoice-actions">
      ${lineActions[match.kind].map(([text, kind, style]) => button(text, () => onScreen({ kind, at }), style))}
    </div>
  </article>`;
}

type BundleProps = LineProps & { edit: Edit | undefined; open: boolean; onOpen: () => void };

export function bundleCard(props: BundleProps) {
  const { at, line, open, onOpen } = props;
  return html`<article class="filament-invoice-line" data-kind="bundle" aria-label=${`Line ${twoDigits(at)}`}>
    ${
      open
        ? openBundle(props)
        : html`
      <button type="button" class="filament-invoice-eyebrow filament-invoice-bundle-toggle" aria-expanded="false" @click=${onOpen}>
        ${twoDigits(at)} / Bundle ›
      </button>
      <strong>${line.name}</strong>
      <span class="filament-invoice-note">${bundleCount(line)}</span>
    `
    }
  </article>`;
}

const bundleCount = (line: InvoiceLine) =>
  line.spools === null ? "How many spools?" : counted(line.spools, "spool", "spools");

function explain(line: InvoiceLine, edit: Edit | undefined): string {
  if (line.pack === null)
    return "No count was printed on the receipt. Enter the number in this pack before choosing colors.";
  const named = edit?.pack === undefined ? `The name suggests ${counted(line.pack, "spool", "spools")}. ` : "";
  return `${named}The total is shared evenly, free spools included.`;
}

function openBundle({ at, line, edit, currency, onScreen }: BundleProps) {
  const asked = line.pack === null;
  return html`
    <p class="filament-invoice-eyebrow">${twoDigits(at)} / Bundle · Qty ${line.quantity}</p>
    <strong class="filament-invoice-card-title">${line.name}</strong>
    <p class="filament-invoice-bundle-total"><span>${bundleCount(line)}</span><span>${money(line.total, currency)} total</span></p>
    <p class="filament-invoice-note">${explain(line, edit)}</p>
    ${line.price_each === null ? nothing : fields([["Price per spool", money(line.price_each, currency)]])}
    ${button(
      asked ? "Enter count" : "Change count",
      () => onScreen({ kind: "bundle-count", at }),
      `pill ${asked ? "primary" : "secondary"} filament-invoice-count-button`,
    )}
    ${bundleSpools(line.spools ?? 0, edit, (spot) => onScreen({ kind: "color", at, spot }))}
  `;
}

function bundleSpools(spools: number, edit: Edit | undefined, onChoose: (spot: number) => void) {
  if (!spools) return nothing;
  return html`
    <ol class="filament-invoice-options">
      ${Array.from({ length: spools }, (_, spot) => spoolRow(spot, edit, () => onChoose(spot)))}
    </ol>
    <p class="filament-invoice-note">Leave a color unchosen to match it later on the spool page.
      ${capabilities().printers ? "AMS skips it until then." : nothing}</p>
  `;
}

function spoolRow(spot: number, edit: Edit | undefined, onChoose: () => void) {
  const color = colorAt(edit, spot);
  const name = color ? colorOnly(color) : TO_BE_CHOSEN;
  return html`<li><button type="button" class="filament-invoice-bundle-spool"
    aria-label=${`Spool ${spot + 1}: ${name}. Choose a color`} @click=${onChoose}>
    <span class="filament-invoice-bundle-spot">${spot + 1}</span>
    ${swatch({ hex: color?.hex ?? null, size: 24 })}
    <span class="filament-invoice-bundle-color">${name}</span><span class="filament-invoice-note">Choose ›</span>
  </button></li>`;
}
