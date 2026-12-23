import { html } from "lit";
import { alert } from "./card";

export function confirm(
  title: string,
  detail: string,
  label: string,
  working: string,
  notice: string | null,
  busy: boolean,
  cancel: () => void,
  act: () => void,
) {
  function dismiss(event: Event) {
    if (event.type === "click" && event.target !== event.currentTarget) return;
    event.preventDefault();
    if (!busy) cancel();
  }
  return html`<dialog class="filament-settings-confirm" role="alertdialog" aria-modal="true"
    aria-label=${title} @cancel=${dismiss} @click=${dismiss}>
    <div class="filament-settings-confirm-body">
      <h2 class="filament-settings-title">${title}</h2>
      <p>${detail}</p>
      ${alert(notice)}
      <div class="filament-settings-actions">
        <button type="button" class="filament-settings-secondary" autofocus ?disabled=${busy} @click=${cancel}>Cancel</button>
        <button type="button" class="filament-settings-danger" ?disabled=${busy} @click=${act}>${busy ? working : label}</button>
      </div>
    </div>
  </dialog>`;
}

/** Close the top layer when a category hides, without discarding its confirmation. */
export function syncDialogs(host: HTMLElement, visible: boolean) {
  for (const dialog of host.querySelectorAll<HTMLDialogElement>("dialog.filament-settings-confirm")) {
    if (visible && !dialog.open) dialog.showModal();
    if (!visible && dialog.open) dialog.close();
  }
}
