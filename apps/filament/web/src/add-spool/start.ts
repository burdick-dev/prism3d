import { html, nothing } from "lit";
import { catalogAddress, mySpoolsAddress } from "../data/remembered-search";
import { listedText } from "../data/spool-names";
import type { Shelf } from "../data/spools";
import { capabilities } from "../host";
import { link } from "../link";
import { banner } from "../ui";
import type { Start } from "./custom-form";
import type { FilamentCombobox } from "./filament-combobox";

export function chooseStart() {
  const { invoiceAi } = capabilities();
  const documents = invoiceAi ? "PDF, receipt image or order email" : "PDF or order email";
  return html`<div class="filament-add-spool-start">
    <header class="filament-header"><h1 tabindex="-1">Add a spool</h1></header>
    <div class="filament-add-spool-start-columns">
      <section class="filament-add-spool-card" aria-label="How would you like to start?">
        <h2 class="filament-add-spool-title">How would you like to start?</h2>
        <ul class="filament-add-spool-options">
          <li>${link(
            "/filament/invoice",
            html`<span class="filament-add-spool-option-text">
            <strong>Add from invoice <span aria-hidden="true">›</span></strong><span class="filament-add-spool-hint">${documents} · Review every line</span>
          </span>`,
            { className: "filament-add-spool-option", accepts: invoiceAi ? "images" : "documents" },
          )}</li>
          <li>${link(
            catalogAddress(),
            html`<span class="filament-add-spool-option-text">
            <strong>Choose from catalog <span aria-hidden="true">↗</span></strong>
            <span class="filament-add-spool-hint">Find the filament and color, then add its spools.</span>
          </span>`,
            { className: "filament-add-spool-option" },
          )}</li>
        </ul>
        <div>${link(mySpoolsAddress(), "Back to My spools", { className: "link" })}</div>
      </section>
      <aside class="filament-add-spool-card" aria-label="Add now or when it arrives">
        <h2 class="filament-add-spool-title">Add now or when it arrives</h2>
        <p>Import a purchase when you order or after delivery. You decide whether it counts as stock.</p>
      </aside>
    </div>
  </div>`;
}

const kinds: readonly { kind: Start["kind"]; title: string; detail: string }[] = [
  {
    kind: "filament",
    title: "A catalog filament",
    detail: "Copies everything the catalog has for it. You set the color it lacks.",
  },
  {
    kind: "spool",
    title: "One of your spools",
    detail: "Copies its values, with your edits, its size and how it was bought.",
  },
  { kind: "blank", title: "Blank", detail: "For a brand or filament the catalog doesn’t have." },
];

type StartOptions = {
  start: Start;
  name: string | null;
  onStart: (start: Start) => void;
  shelf: Shelf | null;
  shelfError: string | null;
  combo: FilamentCombobox;
  radioName: string;
};

export function startFrom({ start, name, onStart, shelf, shelfError, combo, radioName }: StartOptions) {
  const choose = (kind: Start["kind"]) => {
    if (kind === start.kind) return;
    onStart(kind === "filament" ? { kind, id: "" } : kind === "spool" ? { kind, code: "" } : { kind });
  };
  return html`<section class="filament-add-spool-card" aria-label="Start from">
    <h2 class="filament-add-spool-title">Start from</h2>
    <div class="filament-add-spool-kinds" role="radiogroup" aria-label="Start from">
      ${kinds.map(
        ({ kind, title, detail }) => html`<label class="filament-add-spool-kind">
        <span class="filament-add-spool-radio-label"><input type="radio" class="filament-add-spool-radio" name=${radioName} .checked=${start.kind === kind}
          @change=${() => choose(kind)}>${title}</span>
        <small class="filament-add-spool-hint">${detail}</small>
      </label>`,
      )}
    </div>
    ${start.kind === "filament" ? combo.view({ chosen: start.id, name, onStart }) : nothing}
    ${start.kind === "spool" ? spoolChoice(start.code, onStart, shelf, shelfError) : nothing}
  </section>`;
}

function spoolChoice(chosen: string, onStart: StartOptions["onStart"], shelf: Shelf | null, error: string | null) {
  const spools = (shelf?.groups ?? []).flatMap((group) =>
    group.spools.map((spool) => ({
      code: spool.code,
      name: [
        listedText(spool.color?.name, spool.code),
        group.filament && `${group.filament.brand} ${group.filament.name}`,
      ]
        .filter(Boolean)
        .join(" · "),
    })),
  );
  return html`<label class="filament-add-spool-field filament-add-spool-wide">
    <span class="filament-add-spool-field-name">Your spool</span>
    <select class="filament-add-spool-input" .value=${chosen} @change=${(event: Event) => {
      if (event.target instanceof HTMLSelectElement) onStart({ kind: "spool", code: event.target.value });
    }}>
      <option value="" disabled>Choose a spool</option>
      ${spools.map((spool) => html`<option value=${spool.code} ?selected=${chosen === spool.code}>${spool.name}</option>`)}
    </select>
  </label>
  ${error ? banner(error, "shelf-unread") : nothing}`;
}
