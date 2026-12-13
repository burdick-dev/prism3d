import type { Measurement } from "../data/catalog";
import { useFilament } from "../data/use-catalog";
import { Datasheet } from "../filament-page/datasheet";
import "../filament-page/filament-page.css";
import "./spool-datasheet.css";

/**
 * The spool's data sheet results, from its own copy of the catalog. The links to the filament's
 * data and safety sheets are not copied: they come from its catalog page, once it is read and when
 * the catalog has it. Nothing when there is nothing to show.
 */
export function SpoolDatasheet({
  filamentId,
  brand,
  datasheet,
}: {
  filamentId: string;
  brand: string;
  datasheet: Measurement[];
}) {
  const { page } = useFilament(filamentId);
  const links = page?.filament;
  return (
    <Datasheet
      filament={{
        datasheet,
        brand: { name: brand },
        data_sheet_url: links?.data_sheet_url ?? null,
        safety_sheet_url: links?.safety_sheet_url ?? null,
      }}
    />
  );
}
