import { html, nothing } from "lit";
import { projectLink, UPLOADS, WORKSPACE } from "../../screen/navigation";
import { banner } from "../../screen/ui";
import type { Change, ChangeFailure, KeptReason, PrintUpload } from "./api";
import { keptReason, onDay, recoverableUntil, soon, status } from "./status";

export const listTitle = "Your print uploads";
export const detailTitle = "Print upload";
export const discardTitle = "Discard this upload?";

export function frame(title: string, content: unknown) {
  return html`<div class="projects-print-uploads-frame">
    <nav aria-label="Breadcrumb" class="projects-print-uploads-trail">
      ${projectLink(WORKSPACE, "Workspace", { className: "projects-print-uploads-link" })}
      <span aria-hidden="true">/</span>
      ${projectLink(UPLOADS, "Print uploads", {
        className: "projects-print-uploads-link",
        current: title === listTitle,
      })}
    </nav>
    <h1 class="projects-print-uploads-title" tabindex="-1">${title}</h1>
    <div class="projects-print-uploads-panels">${content}</div>
  </div>`;
}

export const aside = (title: string, content: string) =>
  html`<aside class="card projects-print-uploads-panel" aria-label=${title}>
    <h2 class="projects-print-uploads-heading">${title}</h2><p class="projects-print-uploads-note">${content}</p>
  </aside>`;

export const uploadBanner = (content: string, code?: string) => banner(content, code, "projects-print-uploads-banner");

type Actions = {
  busy: boolean;
  change: (change: Change) => void;
  ask: (open: boolean) => void;
};

export function uploadDetails(
  upload: PrintUpload,
  actions: Actions,
  error: ChangeFailure | undefined,
  recovered: boolean,
) {
  const sha = upload.original.sha256;
  return frame(
    detailTitle,
    html`
    <section class="card projects-print-uploads-panel" aria-label=${upload.original.file_name}>
      <h2 class="projects-print-uploads-heading">${upload.original.file_name}</h2>
      <p class="projects-print-uploads-note" title=${sha}>${`${sha.slice(0, 8)}…${sha.slice(-8)}`}</p>
      ${error ? uploadBanner(error.message, error.code) : nothing}
      ${detailBody(upload, actions, recovered)}
    </section>${note(upload)}`,
  );
}

export function confirmation(upload: PrintUpload, { ask, change, busy }: Actions) {
  return frame(
    discardTitle,
    html`<section class="card projects-print-uploads-panel" aria-label=${upload.original.file_name}>
      <h2 class="projects-print-uploads-heading">${upload.original.file_name}</h2>
      <p class="projects-print-uploads-note">
        You can recover it until ${recoverableUntil()}. After that it is removed for good and can't be brought back.
      </p>
      <div class="projects-print-uploads-actions">
        ${action("Discard", () => change({ discarded: true }), busy)}
        ${action("Keep upload", () => ask(false), busy, true)}
      </div>
    </section>
    ${aside("No print needs it", "This upload isn't waiting on any printer, so discarding it doesn't affect a print.")}`,
  );
}

export function action(label: string, click: () => void, disabled = false, secondary = false) {
  return html`<button class=${secondary ? "projects-print-uploads-action secondary" : "projects-print-uploads-action"} type="button"
    ?disabled=${disabled} @click=${click}>${label}</button>`;
}

const blocked: Record<KeptReason, unknown> = {
  print: html`<p class="projects-print-uploads-strong">Can't discard while a print needs it</p>
    <p>You can discard this upload after the print finishes or is cancelled. Until then it is kept and won't expire.</p>`,
  unconfirmed_print: html`<p class="projects-print-uploads-strong">Can't discard yet</p>
    <p>Prism3D can't yet tell whether this print started. The upload is kept until that is settled, however long it takes.</p>`,
  recorded_print: html`<p>An upload used by a recorded print can't be discarded here.</p>`,
  library: html`<p>It now follows that project's rules, so Discard isn't offered here.</p>`,
  pinned: html`<p>Unpin it first if you want to discard it.</p>`,
};

function detailBody(upload: PrintUpload, { change, busy, ask }: Actions, recovered: boolean) {
  if (upload.state === "kept") {
    const reason = keptReason(upload);
    return html`<p>${status(upload)}</p>${reason ? html`<div role="status" data-kept-reason=${reason}>${blocked[reason]}</div>` : nothing}
      ${upload.reasons.includes("pinned") ? action("Unpin", () => change({ pinned: false }), busy, true) : nothing}`;
  }
  if (upload.state === "discarded") {
    return html`<p>${status(upload)}</p><p>It can't be printed while it is discarded.</p>
      ${action("Recover", () => change({ discarded: false }), busy)}`;
  }
  return html`${unused(upload, recovered)}<div class="projects-print-uploads-actions">
    ${action(soon(upload) === null ? "Pin" : "Pin to keep", () => change({ pinned: true }), busy)}
    ${action("Discard", () => ask(true), busy, true)}
  </div>`;
}

function unused(upload: PrintUpload, recovered: boolean) {
  const date = onDay(upload.removes_at ?? upload.uploaded_at);
  if (recovered)
    return html`<p role="status" class="projects-print-uploads-strong">Recovered</p>
    <p>Its 30 days start again today. Removed automatically on ${date} unless you pin it.</p>`;
  const days = soon(upload);
  const within = days === null ? "" : days <= 1 ? "within a day" : `in ${days} days`;
  return html`<p>Uploaded ${onDay(upload.uploaded_at)} · Not used yet</p>
    ${
      days === null
        ? html`<p>Removed automatically on ${date} unless you pin it.</p>`
        : html`<p class="projects-print-uploads-strong">Removed automatically ${within}, on ${date}</p>`
    }`;
}

function note(upload: PrintUpload) {
  if (upload.state === "kept")
    return aside("Kept for you", "Nothing removes this upload automatically while this is true.");
  if (upload.state === "discarded")
    return aside(
      `After ${onDay(upload.removes_at ?? Date.now())}`,
      "The file is removed for good. To print it again, upload it again.",
    );
  if (soon(upload) !== null) return aside("Keep it longer", "Pin it to stop automatic removal.");
  return aside(
    "Only you can see this",
    "This upload is private to your profile. Other people can't open it or see its name.",
  );
}
