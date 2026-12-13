import type { Measurement } from "../data/catalog";
import type { Spool } from "../data/spools";
import { useFilament } from "../data/use-catalog";
import { Datasheet } from "../filament-page/datasheet";
import "../filament-page/filament-page.css";
import "./spool-datasheet.css";

/**
 * The spool's data sheet results, from its own copy of the catalog, shown at once. The links to the
 * filament's data and safety sheets are not copied: a linked spool adds them from its catalog page,
 * once it is read and when the catalog has it. A custom spool has no catalog page, so no links.
 * Nothing when there is nothing to show.
 */
export function SpoolDatasheet({ spool }: { spool: Spool }) {
  const filament = spool.filament;
  if (!filament) return null;
  if (spool.custom || !filament.id) return <Results brand={filament.brand} datasheet={spool.datasheet} links={null} />;
  return <LinkedDatasheet filamentId={filament.id} brand={filament.brand} datasheet={spool.datasheet} />;
}

type Sheets = { data_sheet_url: string | null; safety_sheet_url: string | null };

function LinkedDatasheet({
  filamentId,
  brand,
  datasheet,
}: {
  filamentId: string;
  brand: string;
  datasheet: Measurement[];
}) {
  const { page } = useFilament(filamentId);
  return <Results brand={brand} datasheet={datasheet} links={page?.filament ?? null} />;
}

function Results({ brand, datasheet, links }: { brand: string; datasheet: Measurement[]; links: Sheets | null }) {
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
