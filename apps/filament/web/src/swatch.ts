import { html } from "lit";
import { swatchFill } from "./data/format";

/** The name beside the dot is its accessible label. */
export function swatch({ hex, hexes, size = 24 }: { hex: string | null; hexes?: string[] | undefined; size?: number }) {
  const fill = swatchFill(hex, hexes);
  return html`<span class=${`swatch filament-inventory-swatch${fill ? "" : " unknown"}`} aria-hidden="true"
    style=${`width:${size}px;height:${size}px;${fill ? `background:${fill}` : ""}`}></span>`;
}
