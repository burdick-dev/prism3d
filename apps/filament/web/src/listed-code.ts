import { html } from "lit";

export function listedCode(code: string) {
  return html`<span class="listed-code filament-inventory-listed-code"> · ${code}</span>`;
}
