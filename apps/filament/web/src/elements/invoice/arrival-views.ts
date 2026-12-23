import { html, nothing } from "lit";
import { counted } from "../../data/format";
import { type InvoiceReview, money } from "../../data/invoice";
import { MY_SPOOLS } from "../../data/remembered-search";
import { productName } from "../../frame";
import { capabilities } from "../../host";
import { TO_BE_CHOSEN } from "../../invoice/edits";
import { link } from "../../link";
import { labelLink } from "../../receive/label-link";
import { banner } from "../../ui";
import { orderFields } from "./review";
import { aside, button, card, columns, discard, fields } from "./templates";

export type Order = { order: InvoiceReview["order"]; spools: number; total: number };
export type Added = { codes: string[]; names: string[]; labels: boolean; place: string | null };

function orderAside({ order, spools, total }: Order, title: string) {
  return aside(
    title,
    fields([
      ["Spools to add", counted(spools, "spool", "spools")],
      ["Net merchandise", money(total, order.currency)],
      ...orderFields(order),
    ]),
  );
}

function option(title: string, detail: string, action: () => void) {
  return html`<li><button type="button" class="filament-invoice-option" @click=${action}>
    <span class="filament-invoice-identity"><strong>${title}</strong><span class="filament-invoice-note">${detail}</span></span>
  </button></li>`;
}

export function arrivalStep(order: Order, onArrived: () => void, onOrdered: () => void, onBack: () => void) {
  return columns(
    card(
      "Choose what is true today",
      html`
      <ul class="filament-invoice-options">
        ${option("Arrived", "Choose a place. Labels are optional.", onArrived)}
        ${option("On order", "No place or stock until you receive them.", onOrdered)}
      </ul>
      <div class="filament-invoice-actions">${button("Back to review", onBack, "link")}</div>`,
    ),
    orderAside(order, "Purchase"),
  );
}

export function labelsStep(order: Order, place: string, onLabels: (labels: boolean) => void, onChange: () => void) {
  return columns(
    card(
      "Labels are optional",
      html`
      <p>${place}</p>
      <p class="filament-invoice-note">Choose whether to open the labels after import. You can print later from a spool.</p>
      <div class="filament-invoice-actions">
        ${button("Without labels", () => onLabels(false))}${button("With labels", () => onLabels(true))}
      </div>
      <div class="filament-invoice-actions">${button("Change place", onChange, "link")}${discard()}</div>`,
    ),
    orderAside(order, "Purchase details"),
  );
}

function countedList(names: string[]) {
  return html`<ul class="filament-invoice-counted">${names.map((name) => html`<li>${name}</li>`)}</ul>`;
}

type Check = {
  order: Order;
  place: string | null;
  labels: boolean;
  counts: string[];
  onImport: (() => void) | null;
  onBack: (() => void) | null;
};

function destination(place: string | null, labels: boolean) {
  if (place === null) {
    const matching = capabilities().printers ? "AMS matching, " : "";
    return html`<p class="filament-invoice-note">No place. Excluded from stock, ${matching}usage and drying until received.</p>`;
  }
  return html`<p>${place}</p><p class="filament-invoice-note">${labels ? "Labels open after import" : "No labels requested"}</p>`;
}

export function checkStep({ order, place, labels, counts, onImport, onBack }: Check) {
  return columns(
    card(
      place === null ? "On order" : "Arrived",
      html`
      ${destination(place, labels)}${countedList(counts)}
      <div class="filament-invoice-actions">
        ${button(place === null ? "Import on order" : "Import spools", onImport, "pill primary")}
        ${button("Back", onBack, "link")}${discard()}
      </div>`,
    ),
    aside(
      "Order details",
      html`
      <p>${counted(order.spools, "spool", "spools")} from ${order.order.seller}</p>
      <p class="filament-invoice-note">All included spools are saved together. Nothing is written if the import fails.
        The file is not kept.</p>`,
    ),
  );
}

export function importRefused(error: string, counts: string[], onAgain: () => void) {
  return columns(
    card(
      "No spools added",
      html`
      ${banner(error, "import_refused")}
      <p class="filament-invoice-note">The purchase could not be stored. Check the review and try again. No partial stock was created.</p>
      <div class="filament-invoice-actions">${button("Review again", onAgain, "pill primary")}${discard("Discard")}</div>`,
    ),
    aside("Selected lines", countedList(counts)),
  );
}

const viewSpools = () => link(MY_SPOOLS, "View My spools", { className: "filament-invoice-action pill primary" });
const viewOnOrder = (className: string) =>
  link(`${MY_SPOOLS}?ordered=true`, "View on order", {
    className: `filament-invoice-action ${className}`,
  });

/** The service may have saved the purchase. Do not offer a retry that could add it twice. */
export function importUnconfirmed() {
  return card(
    "The spools may have been added",
    html`
    <p>${productName()} did not answer. Check My spools and On order before you import this invoice again.</p>
    <div class="filament-invoice-actions">${viewSpools()}${viewOnOrder("pill secondary")}</div>
  `,
  );
}

const DISCARDED = "Only the purchase fields were saved. The invoice was discarded.";

function chooseLink({ codes, names }: Added) {
  const code = codes[names.indexOf(TO_BE_CHOSEN)];
  return code === undefined
    ? nothing
    : link(`/filament/spools/${encodeURIComponent(code)}?choose`, "Choose filament", {
        className: "filament-invoice-action pill secondary",
      });
}

function inStock(added: Added, place: string) {
  return card(
    "Added to My spools",
    html`
    <p>${counted(added.codes.length, "roll", "rolls")} added · ${place}</p>
    <p class="filament-invoice-note">${DISCARDED}</p>
    ${added.labels ? html`<ul class="filament-invoice-counted">${added.codes.map((code) => html`<li>${labelLink(code)}</li>`)}</ul>` : nothing}
    <div class="filament-invoice-actions">${viewSpools()}${chooseLink(added)}</div>
  `,
  );
}

function waiting(added: Added) {
  const uses = capabilities().printers ? "drying, usage or AMS matching" : "drying or usage";
  return card(
    "Waiting for delivery",
    html`
    <p>${counted(added.codes.length, "roll", "rolls")} added</p>
    <p class="filament-invoice-note">No place, stock, ${uses} until receipt.</p>
    <p class="filament-invoice-note">${DISCARDED}</p>
    <div class="filament-invoice-actions">${viewOnOrder("pill primary")}</div>
  `,
  );
}

export function importDone(order: Order, added: Added) {
  return columns(added.place === null ? waiting(added) : inStock(added, added.place), orderAside(order, "Purchase"));
}
