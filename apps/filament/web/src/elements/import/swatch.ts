import { type ImportFilament, swatchOf } from "../../data/import";
import { swatch } from "../../swatch";

export function importSwatch(filament: ImportFilament) {
  return swatch({ ...swatchOf(filament), size: 20 });
}
