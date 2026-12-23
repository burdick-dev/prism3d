import { html, nothing } from "lit";
import { counted } from "../../data/format";
import { dayOf, type InvoiceLine, type InvoiceReview, money } from "../../data/invoice";
import { capabilities } from "../../host";
import { type Edits, isBundle, spoolsOf, totalOf } from "../../invoice/edits";
import { bundleCard, lineCard, type Screen } from "./lines";
import { button, card, columns, discard, fields } from "./templates";

const readers: Record<NonNullable<InvoiceReview["vendor"]>, string> = {
  bambu_lab: "Bambu Lab parser",
  prusa: "Prusa parser",
};

function readerOf(vendor: InvoiceReview["vendor"]) {
  if (!vendor) return "Read with AI";
  return capabilities().invoiceAi ? `${readers[vendor]} · No AI` : readers[vendor];
}

type ReviewProps = {
  name: string;
  review: InvoiceReview;
  note: string | null;
  lines: InvoiceLine[];
  edits: Edits;
  open: number;
  onAgain: () => void;
  onOpen: (at: number) => void;
  onScreen: (screen: Screen) => void;
  onImport: () => void;
};

export function reviewLines({
  name,
  review,
  note,
  lines,
  edits,
  open,
  onAgain,
  onOpen,
  onScreen,
  onImport,
}: ReviewProps) {
  const currency = review.order.currency;
  const label = `${readerOf(review.vendor)} · ${name}`;
  const cards = lines.map((line, at) => {
    const props = { line, at, currency, onScreen };
    return isBundle(line)
      ? bundleCard({ ...props, edit: edits[at], open: open === at, onOpen: () => onOpen(at) })
      : lineCard(props);
  });
  return html`
    ${note === null ? nothing : html`<p class="filament-invoice-note" role="note" aria-label="Backup model reading">${note}</p>`}
    ${review.repeat === null ? nothing : repeat(review.repeat.added_on)}
    ${columns(
      html`<section class="filament-invoice-lines" aria-label=${label}><h2 class="filament-invoice-eyebrow">${label}</h2>${cards}</section>`,
      [card("Order details", fields(orderFields(review.order))), summary(lines, currency, onAgain, onImport)],
    )}
  `;
}

function repeat(added: string) {
  return html`<section class="filament-invoice-repeat" role="note" aria-label="Already imported">
    <strong>This order was imported on ${dayOf(added)}.</strong>
    <span class="filament-invoice-note">Same seller and order number. Nothing was skipped. Check the lines before importing again.</span>
  </section>`;
}

export function orderFields(order: InvoiceReview["order"]): readonly (readonly [string, string | null])[] {
  return [
    ["Purchased from", order.seller],
    ["Order number", order.order_number],
    ["Bought on", order.bought_on ? dayOf(order.bought_on) : null],
    ["Currency", order.currency],
  ];
}

function summary(lines: InvoiceLine[], currency: string | null, onAgain: () => void, onImport: () => void) {
  const spools = spoolsOf(lines);
  return card(
    "Import summary",
    html`
    ${fields([
      ["Spools to add", counted(spools, "spool", "spools")],
      ["Net merchandise", money(totalOf(lines), currency)],
    ])}
    <p class="filament-invoice-note">Promotions included. No tax or shipping.</p>
    ${lines
      .filter((line) => isBundle(line) && line.pack === null)
      .map(
        (line) => html`
      <p>${line.name} isn’t counted until you enter the quantity.</p>
    `,
      )}
    <p class="filament-invoice-note">You can import unmatched rolls and choose the filament later.</p>
    <div class="filament-invoice-actions">
      ${button("Choose arrival", spools > 0 ? onImport : null, "pill primary")}
      ${button("Choose another file", onAgain)}
      ${discard("Cancel", "pill secondary")}
    </div>
  `,
  );
}
