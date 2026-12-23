import { html } from "lit";

export function chip(on: boolean, action: () => void, label: string) {
  return html`<button type="button" class="chip filament-inventory-chip" aria-pressed=${on ? "true" : "false"} @click=${action}>${label}</button>`;
}

/** A select's value can be set only after its dynamic option parts are committed. */
export function syncSelects(host: ParentNode) {
  for (const select of host.querySelectorAll<HTMLSelectElement>("select[data-choice]")) {
    const choice = select.dataset["choice"] ?? "";
    if (select.value !== choice) select.value = choice;
  }
}
