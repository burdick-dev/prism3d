import { swatchFill } from "./data/format";

/** A filament color's dot. Its name is given by the text beside it, so the dot is not announced. */
export function Swatch({ hex, hexes, size = 24 }: { hex: string | null; hexes?: string[] | undefined; size?: number }) {
  const fill = swatchFill(hex, hexes);
  return (
    <span
      className={fill ? "swatch" : "swatch unknown"}
      aria-hidden="true"
      style={{ width: size, height: size, background: fill }}
    />
  );
}
