import { html } from "lit";
import { type Ref, ref } from "lit/directives/ref.js";
import { appHref } from "../app-path";

/** The fragment is also used by the Code links on Places. */
export const PLACE_CODE = "#place-code";

export const placeCodeHref = (code: string, format: "png" | "pdf") =>
  appHref(`/api/filament/labels/places/${encodeURIComponent(code)}.${format}`);

export function placeCode(code: string, name: string, capture: Ref<HTMLAnchorElement>) {
  return html`<section class="filament-place-detail-code place-code" aria-label="Place code">
    <h2 class="filament-place-detail-code-title">Place code</h2>
    <img class="filament-place-detail-code-preview place-code-preview" src=${placeCodeHref(code, "png")} alt=${`Place code for ${name}`} />
    <a ${ref(capture)} class="filament-inventory-pill pill secondary" href=${placeCodeHref(code, "pdf")} target="_blank" rel="noreferrer">
      Print place code
    </a>
  </section>`;
}
