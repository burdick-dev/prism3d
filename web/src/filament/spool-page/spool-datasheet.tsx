import type { Measurement } from "../data/catalog";
import { useFilament } from "../data/use-catalog";
import { Datasheet } from "../filament-page/datasheet";
import "../filament-page/filament-page.css";
import "./spool-datasheet.css";

/**
 * The spool's data sheet results, from its own copy of the catalog, with the links to the
 * filament's data and safety sheets, which are not copied, from its catalog page. Nothing until
 * that page is read, or when there is nothing to show.
 */
export function SpoolDatasheet({ filamentId, datasheet }: { filamentId: string; datasheet: Measurement[] }) {
  const { page } = useFilament(filamentId);
  return page ? <Datasheet filament={{ ...page.filament, datasheet }} /> : null;
}
