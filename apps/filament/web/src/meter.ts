import { html } from "lit";
import { fullness } from "./data/format";

export function meter(remaining: number, starting: number, low: boolean) {
  return html`<span class="meter filament-inventory-meter" aria-hidden="true">
    <span class=${`filament-inventory-level level${low ? " low" : ""}`}
      style=${`width:${fullness(remaining, starting) * 100}%`}></span>
  </span>`;
}
