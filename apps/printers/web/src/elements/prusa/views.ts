import { html, nothing } from "lit";
import type { Ref } from "lit/directives/ref.js";
import { ref } from "lit/directives/ref.js";
import type { PersonalPrinter } from "../../fleet-data/fleet-printer";
import type { PrusaPrinter } from "../../fleet-data/prusa-fleet";
import type { PrusaLink } from "../../fleet-data/prusa-links";
import { type Draft, editChanges, editFields } from "./edit";
import { captureAge, type PrivateSnapshot } from "./snapshot";

export type PrivateAction = "edit" | "remove" | "refresh";
export type Feedback =
  | { readonly state: "idle" | "busy" }
  | { readonly state: "failed"; readonly action: PrivateAction };

function notice(feedback: Feedback) {
  return feedback.state === "failed"
    ? html`<p class="banner printers-prusa-alert" role="alert" data-error=${`${feedback.action}_failed`}>
      Could not ${feedback.action} this printer. Try again later.
    </p>`
    : nothing;
}

export function detailsView({
  source,
  printer,
  link,
  visible,
  admin,
  feedback,
  refresh,
}: {
  readonly source: PrusaPrinter;
  readonly printer: PersonalPrinter | undefined;
  readonly link: PrusaLink | undefined;
  readonly visible: boolean;
  readonly admin: boolean;
  readonly feedback: Feedback;
  readonly refresh: () => void;
}) {
  const job = admin && link && (printer?.reading.tone === "printing" || printer?.reading.tone === "paused");
  const transport = printer?.reading.tone === "paused" ? "Resume" : "Pause";
  const busy = feedback.state === "busy";
  return html`
    ${visible && (!link || link.fresh) ? connectionDetails(source, printer) : nothing}
    <div class="printers-prusa-check">
      ${
        job
          ? html`<button type="button" class="secondary" disabled>${transport}</button>
        <button type="button" class="secondary" disabled>Stop</button>`
          : nothing
      }
      ${
        !link && source.checked_at
          ? html`<p class="printers-prusa-last-check">
        ${source.stale ? html`<strong>Saved readings · </strong>` : nothing}
        Last checked <time datetime=${source.checked_at}>${new Date(source.checked_at).toLocaleString()}</time>
      </p>`
          : nothing
      }
      <button type="button" class="secondary" ?disabled=${busy} @click=${refresh}>${busy ? "Refreshing…" : "Refresh"}</button>
      ${notice(feedback)}
    </div>
  `;
}

function connectionDetails(source: PrusaPrinter, printer: PersonalPrinter | undefined) {
  const details = [
    ["Nozzle diameter", printer?.diameter == null ? null : `${printer.diameter} mm`],
    ["Firmware", printer?.firmware],
    ["Connection", source.connection],
    ["Location", source.location],
    ["At last check", source.online ? "Online" : null],
  ];
  return html`<section aria-label="Prusa Connect details">
    <dl class="printers-prusa-facts">
      ${details.map(([name, value]) =>
        value
          ? html`<dt class="printers-prusa-fact">${name}</dt>
        <dd class="printers-prusa-fact-value">${value}</dd>`
          : nothing,
      )}
    </dl>
    <p class="printers-prusa-hint">Private to your profile · Updates while viewing</p>
  </section>`;
}

const LABEL = {
  closed: "View snapshot",
  loading: "Loading snapshot…",
  ready: "Refresh snapshot",
  failed: "Retry snapshot",
};

export function snapshotView(
  view: PrivateSnapshot["view"],
  trigger: Ref<HTMLButtonElement>,
  request: () => void,
  close: () => void,
  failed: (url: string) => void,
) {
  return html`<section class="printers-prusa-photo" aria-label="Private Prusa Connect snapshot">
    <div class="printers-prusa-photo-actions">
      <span class="printers-prusa-photo-source">Private · Prusa Connect</span>
      <button type="button" class="link printers-prusa-photo-button" ${ref(trigger)}
        ?disabled=${view.state === "loading"} @click=${request}>${LABEL[view.state]}</button>
      ${
        view.state === "closed"
          ? nothing
          : html`<button type="button" class="link printers-prusa-photo-button"
        aria-label="Close snapshot" @click=${close}>Close</button>`
      }
    </div>
    ${view.state === "ready" ? image(view, failed) : nothing}
    ${
      view.state === "failed"
        ? html`<p class="banner printers-prusa-alert" role="alert" data-error=${view.code}>
      ${view.message}</p>`
        : nothing
    }
  </section>`;
}

function image({ url, capture }: Extract<PrivateSnapshot["view"], { state: "ready" }>, failed: (url: string) => void) {
  const age = captureAge(capture, Date.now());
  return html`
    <div class="printers-prusa-frame">
      <img class="printers-prusa-image" src=${url} alt="Prusa Connect snapshot" draggable="false" @error=${() => failed(url)}>
    </div>
    <div data-stale=${age.stale ? "true" : "false"}>
      <time datetime=${capture.capturedAt} title=${new Date(capture.capturedAt).toLocaleString()}>Captured ${age.text} ago</time>
      ${age.stale ? html` · <strong class="printers-prusa-stale">Stale</strong>` : nothing}
    </div>`;
}

interface DialogView {
  readonly id: string;
  readonly printer: PrusaPrinter;
  readonly dialog: Ref<HTMLDialogElement>;
  readonly focus: Ref<HTMLElement>;
  readonly feedback: Feedback;
  readonly cancel: (event?: Event) => void;
}

interface EditDialog extends DialogView {
  readonly draft: Draft;
  readonly patch: (change: Partial<Draft>) => void;
  readonly save: () => void;
  readonly unlink: () => void;
  readonly addLocal: () => void;
}

export function editDialog(view: EditDialog) {
  const { id, printer, draft, dialog, focus, feedback, cancel, save, unlink, addLocal } = view;
  const busy = feedback.state === "busy";
  const title = printer.local_id ? "Manage Prusa Connect" : "Edit printer";
  const note = printer.local_id
    ? `Connected via ${printer.connection}. Personal labels are used when the shared printer is removed.`
    : "These changes apply only to your Prism3D profile, not to Prusa Connect.";
  return html`<dialog class="printers-prusa-dialog" aria-labelledby=${`${id}-title`} ${ref(dialog)} @cancel=${cancel}>
    <div class="printers-prusa-dialog-body">
      <h2 class="printers-prusa-title" id=${`${id}-title`} tabindex="-1" ${ref(focus)}>${title}</h2>
      <p class="printers-prusa-hint">${note}</p>
      <form class="printers-prusa-form" aria-label=${title} @submit=${(event: SubmitEvent) => {
        event.preventDefault();
        save();
      }}>
        ${editFields({ ...view, busy })}
        ${notice(feedback)}
        <div class="printers-prusa-dialog-actions">
          <button type="button" data-action="secondary" ?disabled=${busy} @click=${cancel}>Cancel</button>
          <button type="submit" data-action="primary" ?disabled=${busy || !editChanges(printer, draft)}>${busy ? "Saving…" : "Save changes"}</button>
        </div>
      </form>
      ${
        printer.local_id
          ? html`<button type="button" class="link danger printers-prusa-link" ?disabled=${busy}
          @click=${unlink}>Unlink Prusa Connect</button>`
          : printer.can_add_local === true
            ? html`<button type="button" class="printers-prusa-link" data-action="text" ?disabled=${busy}
            @click=${addLocal}>Add local connection</button>`
            : nothing
      }
    </div>
  </dialog>`;
}

export function removeDialog(view: DialogView, confirm: () => void) {
  const { id, printer, dialog, focus, feedback, cancel } = view;
  const busy = feedback.state === "busy";
  const action = printer.local_id ? "Unlink Prusa Connect" : "Remove printer";
  const title = printer.local_id ? `${action}?` : `Remove ${printer.name}?`;
  return html`<dialog class="printers-prusa-dialog" role="alertdialog" aria-modal="true" ${ref(dialog)}
    aria-labelledby=${`${id}-title`} aria-describedby=${`${id}-description`} @cancel=${cancel}
    @click=${(event: MouseEvent) => {
      if (event.target === event.currentTarget) cancel();
    }}>
    <div class="printers-prusa-dialog-body">
      <h2 class="printers-prusa-title" id=${`${id}-title`}>${title}</h2>
      <p class="printers-prusa-hint" id=${`${id}-description`}>Remove this printer only from your profile.
        Your Prusa connection (${printer.connection}), shared printers and other profiles stay unchanged.
        Any private camera on this printer will be unlinked.</p>
      ${notice(feedback)}
      <div class="printers-prusa-dialog-actions">
        <button type="button" class="secondary" ${ref(focus)} ?disabled=${busy} @click=${cancel}>Cancel</button>
        <button type="button" class="danger" ?disabled=${busy} @click=${confirm}>${busy ? "Removing…" : action}</button>
      </div>
    </div>
  </dialog>`;
}
