import { html, nothing } from "lit";
import type { InvoiceProblem } from "../../data/invoice";
import { productName } from "../../frame";
import { banner } from "../../ui";
import { button, card, columns, discard, settingsLink } from "./templates";

const DOCUMENTS = ".pdf,.eml,application/pdf,message/rfc822";
const PARSERS = "Choose a Bambu Lab or Prusa invoice PDF or a saved Bambu Lab order email (.eml).";

type Rejection = "empty" | "single_file";

export type Picker = {
  over: boolean;
  rejection: Rejection | null;
  onOver: (over: boolean) => void;
  onReject: (rejection: Rejection) => void;
  onFile: (file: File) => void;
};

type IntakeProps = {
  id: string;
  allowAi: boolean;
  narrow: boolean;
  chosen: boolean | null;
  picker: Picker;
};

export function choose({ id, allowAi, narrow, chosen, picker }: IntakeProps) {
  const title = "Choose one purchase document";
  return columns(
    html`<section class="filament-invoice-card" aria-label=${title}>
      <p class="filament-invoice-eyebrow">01 / Document</p><h2 class="filament-invoice-card-title">${title}</h2>
      ${dropZone({ id, allowAi, narrow, picker })}
      <p class="filament-invoice-note">
        ${
          allowAi
            ? `Photos and documents that aren’t recognized are read with AI, ${
                chosen === false
                  ? "once you choose a model in Settings → Filament."
                  : "using the models you chose in Settings → Filament."
              }`
            : nothing
        }
        The invoice itself is never saved or logged.
      </p>
      <div class="filament-invoice-actions">${discard("Cancel", "pill secondary")}</div>
    </section>`,
    card("How it’s read", allowAi ? modelInfo(chosen) : html`<p>${PARSERS}</p>`),
  );
}

function modelInfo(chosen: boolean | null) {
  return html`
    <p>Bambu Lab and Prusa invoices use vendor parsers first, without AI. Photos and unrecognized documents are read with AI.</p>
    ${
      chosen === null
        ? nothing
        : html`<p data-model=${chosen ? "chosen" : "none"}>${
            chosen ? "A model is chosen for reading invoices." : "No model chosen for reading invoices yet."
          }</p>`
    }
    ${settingsLink(chosen === false ? "Choose a model" : "Invoice reading settings", "filament")}
  `;
}

function fileSelection(files: FileList, folder: boolean, picker: Picker) {
  const file = files[0];
  if (folder || files.length !== 1 || !file) return picker.onReject("single_file");
  if (!file.size) return picker.onReject("empty");
  picker.onFile(file);
}

function dropZone({ id, allowAi, narrow, picker }: Omit<IntakeProps, "chosen">) {
  const openInput = (zone: Element | null) => zone?.querySelector<HTMLInputElement>("input[type=file]")?.click();
  const open = (event: Event) => {
    if (!(event.target instanceof Element) || event.target.closest("button, input")) return;
    if (event.currentTarget instanceof Element) openInput(event.currentTarget);
  };
  const fromInput = (event: Event) => {
    const field = event.currentTarget;
    if (!(field instanceof HTMLInputElement)) return;
    if (field.files?.length) fileSelection(field.files, false, picker);
    field.value = "";
  };
  const fromDrop = (event: DragEvent) => {
    event.preventDefault();
    picker.onOver(false);
    const transfer = event.dataTransfer;
    if (!transfer) return;
    const folder = Array.from(transfer.items ?? []).some((item) => item.webkitGetAsEntry?.()?.isDirectory);
    fileSelection(transfer.files, folder, picker);
  };
  const leave = (event: DragEvent) => {
    const target = event.currentTarget;
    if (target instanceof Node && event.relatedTarget instanceof Node && target.contains(event.relatedTarget)) return;
    picker.onOver(false);
  };
  const prompt = narrow ? (allowAi ? "Choose a file or take a photo" : "Choose a file") : "Drop your invoice here";
  const problem = rejectionText(picker.rejection, allowAi);
  return html`<fieldset class="filament-invoice-drop-zone" aria-label="Invoice file" data-over=${String(picker.over)}
    @click=${open} @dragenter=${() => picker.onOver(true)} @dragover=${(event: DragEvent) => event.preventDefault()}
    @dragleave=${leave} @drop=${fromDrop}>
    <strong class="filament-invoice-card-title">${picker.over ? "Release to read" : prompt}</strong>
    <span class="filament-invoice-note" id=${id}>${allowAi ? "One PDF, image or .eml file" : "One PDF or .eml file"}</span>
    <input hidden type="file" accept=${allowAi ? `${DOCUMENTS},image/*` : DOCUMENTS}
      aria-label="Choose file" @change=${fromInput}>
    <button type="button" class="filament-invoice-action pill secondary" aria-describedby=${id}
      @click=${(event: Event) => {
        if (event.currentTarget instanceof Element) openInput(event.currentTarget.closest("fieldset"));
      }}>Choose file</button>
  </fieldset>
  ${problem && picker.rejection ? banner(problem, picker.rejection) : nothing}`;
}

function rejectionText(rejection: Rejection | null, allowAi: boolean) {
  if (!rejection) return null;
  if (rejection === "empty") return "This file is empty.";
  return allowAi ? "Choose one invoice PDF, image or saved .eml." : PARSERS;
}

export function reading(name: string, onCancel: () => void) {
  return columns(
    html`<section class="filament-invoice-card" aria-busy="true" aria-label=${`Reading ${name}`}>
      <p class="filament-invoice-eyebrow">01 / Reading</p>
      <h2 class="filament-invoice-card-title">Reading ${name}</h2>
      <p role="status">Reading purchase lines, pack sizes and discounts.</p>
      <div class="filament-invoice-actions">${button("Cancel", onCancel)}</div>
    </section>`,
    card("Before import", html`<p>No spools are saved while the file is read.</p>`),
  );
}

const problems: Record<InvoiceProblem["code"], [string, string, string?]> = {
  no_parser: ["We couldn’t read this file", PARSERS],
  unreadable: [
    "We couldn’t read this file",
    "Choose an unlocked PDF, a readable image or a complete .eml export.",
    "Choose an unlocked PDF or a complete .eml export.",
  ],
  too_large: [
    "File exceeds the upload limit",
    "Use a smaller image or the original invoice PDF. No spools were added.",
    "Choose a file no larger than 16 MB. No spools were added.",
  ],
  not_supported: [
    "Choose one supported file",
    "Use one invoice PDF, image or saved .eml. Outlook .msg, links and multiple files aren’t supported.",
    PARSERS,
  ],
  failed: ["The file wasn’t read", "Couldn’t reach the filament service. Try again.", "Try again."],
};

export function fileProblem(problem: InvoiceProblem, allowAi: boolean, onAgain: () => void) {
  const [title, recovery, parserOnly] = problems[problem.code];
  return columns(
    html`<section class="filament-invoice-card" aria-label=${title}>
      <p class="filament-invoice-eyebrow">Try another document</p><h2 class="filament-invoice-card-title">${title}</h2>
      <p role="alert" data-error=${problem.code}>${!allowAi && parserOnly ? parserOnly : recovery}</p>
      <div class="filament-invoice-actions">${button("Choose another file", onAgain, "pill primary")}${discard("Cancel", "pill secondary")}</div>
    </section>`,
    card("Nothing saved", html`<p>${productName()} does not keep or log the invoice.</p>`),
  );
}
