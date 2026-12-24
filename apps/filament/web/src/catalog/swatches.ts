import type { Color } from "../data/catalog";
import "./swatches.css";

/** A display fallback paints a swatch, but never goes into the color record. */
export function catalogSwatch({ hex, hexes }: Pick<Color, "hex" | "hexes">, approximate?: string) {
  const sourced = hex ?? hexes[0];
  if (sourced) return { kind: "sourced" as const, hex: sourced, hexes };
  if (approximate) return { kind: "approximate" as const, hex: approximate, hexes };
  return { kind: "unknown" as const, hex: null, hexes };
}
