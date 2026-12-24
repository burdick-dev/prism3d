import { html } from "lit";
import { styleMap } from "lit/directives/style-map.js";
import type { Color } from "../data/catalog";
import { swatchFill } from "../data/format";

/** A display fallback paints a swatch, but never goes into the color record. */
export function catalogSwatch({ hex, hexes }: Pick<Color, "hex" | "hexes">, approximate?: string) {
  const sourced = hex ?? hexes[0];
  if (sourced) return { kind: "sourced" as const, hex: sourced, hexes };
  if (approximate) return { kind: "approximate" as const, hex: approximate, hexes };
  return { kind: "unknown" as const, hex: null, hexes };
}

export function catalogDot({ hex, hexes, size = 24 }: { hex: string | null; hexes?: string[]; size?: number }) {
  const background = swatchFill(hex, hexes);
  return html`<span class=${background ? "swatch" : "swatch unknown"} aria-hidden="true" style=${styleMap({
    display: "inline-block",
    flex: "none",
    width: `${size}px`,
    height: `${size}px`,
    border: `1px ${background ? "solid" : "dashed"} var(--line)`,
    borderRadius: "50%",
    background: background ?? "var(--sunken)",
  })}></span>`;
}
