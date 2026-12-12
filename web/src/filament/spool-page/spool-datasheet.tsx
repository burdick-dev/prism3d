import { useFilament } from "../data/use-catalog";
import { Datasheet } from "../filament-page/datasheet";
import "../filament-page/filament-page.css";
import "./spool-datasheet.css";

/** The spool's filament's datasheet, as its catalog page shows it; nothing until it is read or when it has none. */
export function SpoolDatasheet({ filamentId }: { filamentId: string }) {
  const { page } = useFilament(filamentId);
  return page ? <Datasheet filament={page.filament} /> : null;
}
