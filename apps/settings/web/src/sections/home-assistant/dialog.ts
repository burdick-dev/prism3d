import { html, type TemplateResult } from "lit";
import { banner } from "./view";

export function dialog(
  id: string,
  heading: string,
  kind: "dialog" | "alertdialog",
  cancel: () => void,
  content: TemplateResult,
) {
  return html`
    <dialog class="dialog settings-page-ha-dialog ${kind === "alertdialog" ? "ha-confirm-dialog" : "ha-device-dialog settings-page-ha-device-dialog"}"
      role=${kind} aria-labelledby=${id}
      @cancel=${(event: Event) => {
        event.preventDefault();
        cancel();
      }}>
      <div class="dialog-body settings-page-ha-dialog-body">
        <h2 class="settings-page-ha-dialog-heading" id=${id} tabindex="-1">${heading}</h2>
        ${content}
      </div>
    </dialog>`;
}

export function confirmation(
  id: string,
  label: string,
  copy: string,
  busy: boolean,
  error: string | null,
  cancel: () => void,
  confirm: () => void,
) {
  return dialog(
    id,
    `${label}?`,
    "alertdialog",
    cancel,
    html`<p class="settings-page-ha-dialog-copy">${copy}</p>
      ${error ? banner(error) : ""}
      <div class="actions settings-page-ha-actions">
        <button type="button" class="secondary settings-page-ha-secondary" ?disabled=${busy} @click=${cancel}>Cancel</button>
        <button type="button" class="settings-page-ha-primary" ?disabled=${busy} @click=${confirm}>${busy ? "Removing…" : label}</button>
      </div>`,
  );
}

/** The dialog and its draft stay mounted while another category is visible. */
export class ModalFocus {
  private active: HTMLDialogElement | null = null;
  private opener: HTMLElement | null = null;
  private title = "";
  private fallback = false;

  remember(event: Event) {
    this.opener = event.currentTarget instanceof HTMLElement ? event.currentTarget : null;
    this.fallback = false;
  }

  preferFallback() {
    this.fallback = true;
  }

  sync(dialog: HTMLDialogElement | null, visible: boolean, fallback: HTMLElement | null) {
    if (this.active !== dialog || !visible) {
      this.active?.close();
      this.active = null;
      this.title = "";
    }
    if (!visible) return;
    if (!dialog) return this.restore(fallback);
    if (!dialog.open) dialog.showModal();
    this.active = dialog;
    this.focusTitle(dialog);
  }

  private focusTitle(dialog: HTMLDialogElement) {
    const heading = dialog.querySelector("h2");
    const title = heading?.textContent ?? "";
    if (title !== this.title) {
      this.title = title;
      heading?.focus();
    }
  }

  dispose() {
    this.active?.close();
    this.active = null;
    this.opener = null;
    this.title = "";
    this.fallback = false;
  }

  private restore(fallback: HTMLElement | null) {
    if (!this.opener && !this.fallback) return;
    if (!this.fallback) this.opener?.focus();
    if (this.fallback || this.opener?.ownerDocument.activeElement !== this.opener) fallback?.focus();
    this.opener = null;
    this.fallback = false;
  }
}
