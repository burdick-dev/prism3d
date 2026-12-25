import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing, type TemplateResult } from "lit";
import { learnMore } from "../../../../../../shared/web/src/help/controls";
import { settingsHelp } from "../../../manifest.json";
import type { Lifetime, OverlayPrinter, OverlayToken } from "../../settings/overlay-api";
import { type OverlayOptions, outputSize } from "../../settings/overlay-options";
import { answer, banner, settingsHeading } from "../../settings/view";
import { overlaySelect } from "./controls";

export const lifetimeLabels: Record<Lifetime, string> = { 1: "1 hour", 24: "24 hours", 720: "30 days", 8760: "1 year" };
const lifetimes: readonly Lifetime[] = [1, 24, 720, 8760];
export type LinkDraft = { printer: OverlayPrinter; options: OverlayOptions; label: string; hours: Lifetime };
export type CreationStatus = "ready" | "pending" | "conflict" | "failed";
export type RevocationStatus = Exclude<CreationStatus, "conflict">;

export function linkDialog(
  uid: string,
  name: string,
  css: string,
  contents: TemplateResult,
  close: () => void,
  description?: string,
) {
  const id = `${uid}-dialog`;
  return html`<dialog class=${`dialog printers-settings-dialog printers-streaming-overlays-dialog ${css}`} aria-labelledby=${id}
    role=${description ? "alertdialog" : nothing} aria-describedby=${description ?? nothing}
    @cancel=${(event: Event) => {
      event.preventDefault();
      close();
    }}>
    <div class="dialog-body printers-streaming-overlays-dialog-body">
      <h2 class="printers-streaming-overlays-dialog-title" id=${id} tabindex="-1" data-modal-focus=${name}>${name}</h2>
      ${contents}
    </div>
  </dialog>`;
}

export function outputDialog(uid: string, frame: TemplateResult, close: () => void) {
  const contents = html`
    ${frame}<div class="actions printers-streaming-overlays-actions">
      <button type="button" class="printers-streaming-overlays-button" @click=${close}>Close</button>
    </div>`;
  return linkDialog(uid, "View output", "overlay-output printers-streaming-overlays-output", contents, close);
}

type CreationForm = {
  draft: LinkDraft;
  details: readonly string[];
  status: CreationStatus;
  disabled: boolean;
  change(): void;
  cancel(): void;
  submit(): void;
};

function creationError(status: CreationStatus) {
  if (status === "conflict") {
    return banner(
      "The printer or camera changed. Cancel and check the preview before creating a new link.",
      "printer_changed",
    );
  }
  if (status === "failed")
    return banner("Could not confirm creation. Check Overlay tokens before trying again.", "unconfirmed");
  return nothing;
}

export function creationForm({ draft, details, status, disabled, change, cancel, submit }: CreationForm) {
  const pending = status === "pending";
  return html`
    <p>${draft.printer.name} · ${outputSize(draft.options)}</p>
    <form class="printers-streaming-overlays-stack printers-streaming-overlays-form" @submit=${(event: Event) => {
      event.preventDefault();
      submit();
    }}>
      <label class="printers-streaming-overlays-field">Label
        <input class="printers-streaming-overlays-input" maxlength="60" .value=${draft.label}
          ?disabled=${pending} @input=${(event: Event) => {
            if (!(event.currentTarget instanceof HTMLInputElement)) return;
            draft.label = event.currentTarget.value;
            change();
          }}>
      </label>
      ${overlaySelect(
        "Expires after",
        draft.hours,
        lifetimes.map((hour) => [hour, lifetimeLabels[hour]]),
        (value) => {
          const hour = lifetimes.find((item) => String(item) === value);
          if (hour === undefined) return;
          draft.hours = hour;
          change();
        },
        pending,
      )}
      <div><strong>Anyone with the link can see</strong>
        <p>${details.length ? `${details.join(" · ")}. No controls or other printers.` : "Nothing selected."}</p>
      </div>
      ${creationError(status)}
      <div class="overlay-choices printers-streaming-overlays-choices">
        <button type="button" class="secondary printers-streaming-overlays-button" ?disabled=${pending} @click=${cancel}>Cancel</button>
        <button type="submit" class="printers-streaming-overlays-button" ?disabled=${disabled}>
          ${pending ? "Creating…" : "Create link"}
        </button>
      </div>
    </form>
  `;
}

export type IssuedLink = { url: string; description: string };

export function browserSource(link: IssuedLink, notice: string, copy: () => void, done: () => void) {
  return html`<section class="settings-card settings-page-card overlay-link printers-streaming-overlays-stack" aria-label="Browser source">
    <h2 class="settings-page-card-title" tabindex="-1" data-issued-heading>Browser source</h2>
    <p class="quiet">Copy this URL into OBS now. It’s shown only once. Anyone with this link can view it.</p>
    ${learnMore(settingsHelp["overlay-browser-source"])}
    <p>${link.description}</p>
    <input class="printers-streaming-overlays-input" data-obs-url aria-label="OBS URL" readonly autocomplete="off"
      .value=${link.url} @focus=${(event: Event) => {
        if (event.currentTarget instanceof HTMLInputElement) event.currentTarget.select();
      }}>
    <div class="actions printers-streaming-overlays-actions">
      <button type="button" class="printers-streaming-overlays-button" @click=${copy}>Copy URL</button>
      <a class="printers-streaming-overlays-button" href=${link.url} rel="noopener noreferrer" target="_blank">Open overlay</a>
      <button type="button" class="link" @click=${done}>Done</button>
    </div>
    ${notice ? html`<p role="status">${notice}</p>` : nothing}
  </section>`;
}

function lifetimeLabel(seconds: number) {
  const [size, unit] = seconds > 86400 ? [86400, "day"] : seconds > 3600 ? [3600, "hour"] : [60, "minute"];
  const count = Math.ceil(seconds / size);
  return `${count} ${unit}${count === 1 ? "" : "s"} left`;
}

export function tokenPrinter(token: OverlayToken, printers: readonly OverlayPrinter[]) {
  return printers.find(({ id }) => id === token.printer_id)?.name ?? "Unknown printer";
}

export function tokenList(
  printers: readonly OverlayPrinter[],
  read: ReadValue<OverlayToken[]> | undefined,
  retry: () => void,
  revoke: (token: OverlayToken, opener: EventTarget | null) => void,
) {
  const tokens = answer(read);
  return html`
    ${settingsHeading("Overlay tokens", undefined, undefined, "Read-only links · one printer per link")}
    ${learnMore(settingsHelp["overlay-tokens"])}
    ${
      read?.status === "failed"
        ? html`
      ${banner("Could not read overlay tokens. Any tokens shown may be out of date.", "read_failed")}
      <button type="button" class="secondary printers-streaming-overlays-button" @click=${retry}>Try again</button>`
        : !tokens
          ? html`<p role="status">Loading overlay tokens…</p>`
          : nothing
    }
    ${tokens?.length === 0 ? html`<p>No overlay tokens yet.</p>` : nothing}
    ${tokens?.map((token) => {
      const seconds = token.expires_at - Date.now() / 1000;
      const inactive = token.revoked ? "Revoked" : seconds <= 0 ? "Expired" : null;
      return html`<article class="overlay-token printers-streaming-overlays-token">
        <div><strong>${token.label}</strong><p class="quiet">${tokenPrinter(token, printers)} · ${inactive ?? lifetimeLabel(seconds)}</p></div>
        ${
          !inactive
            ? html`<button type="button" class="secondary printers-streaming-overlays-button"
          aria-label=${`Revoke ${token.label}`} @click=${(event: Event) => revoke(token, event.currentTarget)}>Revoke</button>`
            : nothing
        }
      </article>`;
    })}
  `;
}

export function revocationForm(
  token: OverlayToken,
  printer: string,
  status: RevocationStatus,
  cancel: () => void,
  revoke: () => void,
  description: string,
) {
  const pending = status === "pending";
  return html`
    <p id=${description}>Stop sharing ${printer} through “${token.label}”? Existing viewers will lose access.</p>
    ${status === "failed" ? banner("Could not revoke this link. Try again.", "revoke_failed") : nothing}
    <div class="actions printers-streaming-overlays-actions">
      <button type="button" class="secondary printers-streaming-overlays-button" ?disabled=${pending} @click=${cancel}>Cancel</button>
      <button type="button" class="danger printers-streaming-overlays-button" ?disabled=${pending}
        @click=${revoke}>${pending ? "Revoking…" : "Revoke link"}</button>
    </div>
  `;
}
