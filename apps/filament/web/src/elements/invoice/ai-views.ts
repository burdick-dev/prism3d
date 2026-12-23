import { html, nothing, type TemplateResult } from "lit";
import type { AiFailure } from "../../data/ai-reading";
import type { FileKind } from "../../data/invoice";
import { catalogAddress } from "../../data/remembered-search";
import type { AiOutcome, IntakeStep } from "../../invoice/reading";
import { link } from "../../link";
import { readingMark } from "./reading-mark";
import { button, card, columns, discard, settingsLink } from "./templates";

const fileLabels: Record<FileKind, string> = { image: "Receipt photo", pdf: "Invoice PDF", email: "Order email" };
const gaveWay: Record<string, string> = {
  timeout: "did not answer in time",
  unreachable: "could not be reached",
  file_refused: "could not read the file",
  key_refused: "was refused by its provider",
  usage_limit: "reached its plan’s usage limit",
};

type Notice = {
  title: string;
  sub?: string;
  notice: string | TemplateResult;
  actions: TemplateResult;
  code?: string;
  busy?: boolean;
};

function aiCard({ title, sub, notice, actions, code, busy }: Notice) {
  const heading = html`<h2 class="filament-invoice-card-title">${title}</h2>${sub ? html`<p>${sub}</p>` : nothing}`;
  return html`<section class="filament-invoice-card" aria-label=${title}>
    ${
      busy
        ? html`<div class="filament-invoice-reading-head">${readingMark(title)}
      <div class="filament-invoice-reading-description">${heading}</div>
    </div>`
        : heading
    }
    <p class="filament-invoice-warning" role=${busy ? "status" : "alert"} data-error=${code ?? nothing}>${notice}</p>
    <div class="filament-invoice-actions">${actions}</div>
  </section>`;
}

export function aiReading({ name, file, backup }: Extract<IntakeStep, { kind: "ai-reading" }>, onStop: () => void) {
  const waiting = "This can take a minute or two. No spools are saved while it reads.";
  const notice = backup
    ? `Your preferred model ${gaveWay[backup.code] ?? "failed"}, so your backup model is reading this file. ${waiting}`
    : `Reading your invoice with AI. ${waiting}`;
  return columns(
    aiCard({
      title: "Reading with AI",
      sub: `${fileLabels[file]} · ${name}`,
      notice,
      actions: button("Stop reading", onStop),
      busy: true,
    }),
    card(
      "Before import",
      html`<p>You review every line before anything is added. Stopping discards the file here; what was
      already sent to the provider can’t be recalled.</p>`,
    ),
  );
}

type FailedActions = { onAgain: () => void; onRetry: () => void };
type FailureView = Notice & { context: [string, string | TemplateResult] };
const anotherModel = (primary = false) =>
  settingsLink("Choose another model", "filament", primary ? "pill secondary" : "text-link");
const cancelImport = () => discard("Cancel import", "text-link");
const addSpool = () => link(catalogAddress(), "Add a spool", { className: "text-link" });
const keyCodes = ["key_refused", "sign_in_again", "plan_not_shared", "no_settings_key"];

export function intakeTitle(step: IntakeStep) {
  if (step.kind === "ai-reading") return "Reading your invoice";
  if (step.kind === "ai-failed") return failureTitle(step.file, step.outcome);
  return "Add from invoice";
}

function failureTitle(file: FileKind, outcome: AiOutcome) {
  switch (outcome.kind) {
    case "no_provider":
      return "A provider is needed";
    case "no_model":
      return "Choose a model to read this invoice";
    case "nothing":
      return "Nothing to import";
    case "both":
      return "Neither model could read this invoice";
    case "one":
      return outcome.failure.code === "file_refused"
        ? `This model could not read the ${file === "image" ? "photo" : "file"}`
        : "This invoice could not be read";
    default: {
      const unreachable: never = outcome;
      throw new Error(`Unexpected AI failure: ${unreachable}`);
    }
  }
}

function refused(file: FileKind): FailureView {
  const photo = file === "image";
  return {
    title: fileLabels[file],
    sub: "Preferred model · No backup",
    code: "file_refused",
    notice: `Your model did not accept the ${photo ? "image, so this photo" : "file, so it"} was not read. Nothing was imported. Choose a different model and try again.`,
    actions: html`${anotherModel(true)}${cancelImport()}`,
    context: [
      "Why this happened",
      "The list includes every model a provider offers, without checking in advance what each can do. Your choice is saved in Filament settings, under Invoice reading.",
    ],
  };
}

function oneFailed(file: FileKind, failure: AiFailure, { onAgain, onRetry }: FailedActions): FailureView {
  const { code, error } = failure;
  if (code === "file_refused") return refused(file);
  const keyed = keyCodes.includes(code);
  const explanation =
    code === "key_refused"
      ? "Your provider refused the saved key, so this file could not be read."
      : code === "unreachable"
        ? "Could not reach your provider, so this file could not be read."
        : html`<span>${error}</span> This file could not be read.`;
  return {
    title: fileLabels[file],
    sub: "Preferred model · No backup",
    code,
    notice: html`${explanation} Nothing was imported, and the file was not sent anywhere else.`,
    actions: html`${
      keyed
        ? html`${settingsLink("Manage provider", "providers", "pill secondary")}${button("Choose another file", onAgain, "text-link")}`
        : html`${button("Try again", onRetry)}${anotherModel()}`
    }${cancelImport()}`,
    context: [
      "What to do",
      keyed
        ? "Fix the connection in Settings → General → AI providers, then choose the file again. Your model choice is kept."
        : "Try again in a moment, or choose a different model in Settings → Filament. Your model choice is kept.",
    ],
  };
}

function bothFailed(file: FileKind, preferred: AiFailure, backup: AiFailure): FailureView {
  return {
    title: fileLabels[file],
    sub: "Preferred and backup models",
    code: `${preferred.code} ${backup.code}`,
    notice: html`Your preferred model failed: <span>${preferred.error}</span><br>
      Your backup model failed: <span>${backup.error}</span><br>Nothing was imported.`,
    actions: html`${anotherModel(true)}${cancelImport()}`,
    context: [
      "Why this happened",
      "The backup model is tried automatically when the preferred model fails. Both were tried here, and each reason is shown. Choose a different model, or try again later. Your choices are kept.",
    ],
  };
}

function noProvider(onAgain: () => void): FailureView {
  return {
    title: "No file sent to AI",
    code: "no_provider",
    notice:
      "This document needs an AI reader. Bambu Lab and Prusa invoices and order emails can be read without AI. Photos always require an image-capable model.",
    actions: html`${settingsLink("Connect a provider", "providers", "pill primary")}${button("Choose another file", onAgain)}`,
    context: [
      "Optional",
      html`You can always enter a spool by hand. Leaving for Settings discards this file; choose it again afterwards. ${addSpool()}`,
    ],
  };
}

function noModel(file: FileKind, onAgain: () => void): FailureView {
  return {
    title: fileLabels[file],
    sub: "No model chosen",
    code: "no_model",
    notice: "This file needs an AI reader, and you have not chosen a model for reading invoices yet. Nothing was sent.",
    actions: html`${settingsLink("Choose a model", "filament", "pill secondary")}
      ${button("Choose another file", onAgain, "text-link")}${addSpool()}`,
    context: [
      "Optional",
      "Bambu Lab and Prusa invoices and order emails are read without AI. You can always add a spool by hand. Leaving for Settings discards this file; choose it again afterwards.",
    ],
  };
}

function nothingFound(code: "no_purchase" | "no_items", onAgain: () => void): FailureView {
  const purchase = code === "no_purchase";
  return {
    title: purchase ? "No purchase found" : "No items found",
    sub: "Read with AI",
    code,
    notice: purchase
      ? "AI read this file but found no purchase in it. Choose a document that lists the items you bought. Nothing was imported."
      : "AI found an order but no item lines it could read. Choose a clearer file, or add the spools by hand. Nothing was imported.",
    actions: html`${button("Choose another file", onAgain)}${purchase ? nothing : addSpool()}${cancelImport()}`,
    context: ["Nothing saved", "The file is never saved or logged."],
  };
}

function failedView(file: FileKind, outcome: AiOutcome, actions: FailedActions): FailureView {
  switch (outcome.kind) {
    case "no_provider":
      return noProvider(actions.onAgain);
    case "no_model":
      return noModel(file, actions.onAgain);
    case "nothing":
      return nothingFound(outcome.code, actions.onAgain);
    case "one":
      return oneFailed(file, outcome.failure, actions);
    case "both":
      return bothFailed(file, outcome.preferred, outcome.backup);
    default: {
      const unreachable: never = outcome;
      throw new Error(`Unexpected AI failure: ${unreachable}`);
    }
  }
}

export function aiFailed(file: FileKind, outcome: AiOutcome, actions: FailedActions) {
  const view = failedView(file, outcome, actions);
  return columns(aiCard(view), card(view.context[0], html`<p>${view.context[1]}</p>`));
}
