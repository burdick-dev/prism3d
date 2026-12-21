import { useEffect } from "react";
import { Banner, Button } from "../../ui";
import { NotInCatalog } from "../add-spool/not-in-catalog";
import { type Card, type Filters, filtersFrom, searchOf } from "../data/catalog";
import { counted, thousands } from "../data/format";
import { navigate, useArrivalFocus } from "../data/location";
import { CATALOG, rememberSearch } from "../data/remembered-search";
import { useOverview, useResults } from "../data/use-catalog";
import { useNarrow } from "../data/use-narrow";
import { Attribution, Sections, StockChange } from "../frame";
import { FilamentCard } from "./card";
import { Chip, FilterLists, FilterRows } from "./filters";
import "./catalog.css";

/** Every filament in the Open Filament Database, searched and filtered by the page's address. */
export function Catalog({ search }: { search: string }) {
  const filters = filtersFrom(search);
  const key = searchOf(filters);
  const narrow = useNarrow();
  const heading = useArrivalFocus<HTMLHeadingElement>();
  useEffect(() => rememberSearch(CATALOG, search), [search]);
  const overview = useOverview();
  const results = useResults(key);
  const change = (next: Partial<Filters>, replace = false) =>
    navigate(CATALOG + searchOf({ ...filters, ...next }), replace);
  const count = overview.value;
  const detail = count
    ? `Every filament in the Open Filament Database: ${thousands(count.filament_count)} from ${thousands(count.brand_count)} brands.`
    : undefined;
  const placeholder =
    narrow && count ? `Search ${thousands(count.filament_count)} filaments` : "Search filaments, brands and colors";
  const found = results.found;
  return (
    <>
      <header className="filament-header">
        <h1 ref={heading} tabIndex={-1}>
          Filament
        </h1>
        {detail ? <p>{detail}</p> : null}
      </header>
      <Sections current="Catalog" />
      <input
        className="filament-search"
        type="search"
        aria-label="Search the catalog"
        placeholder={placeholder}
        value={filters.q}
        onChange={(event) => change({ q: event.target.value }, true)}
      />
      {count && !narrow ? <FilterRows overview={count} filters={filters} change={change} /> : null}
      {count && narrow ? <FilterLists overview={count} filters={filters} change={change} /> : null}
      <div className="result-bar">
        <p aria-live="polite">{resultCount(found, results.error)}</p>
        <Chip on={filters.owned} onClick={() => change({ owned: !filters.owned })}>
          Only what I own
        </Chip>
      </div>
      {overview.error || results.error ? <Banner>{overview.error ?? results.error}</Banner> : null}
      {found ? <Results found={found} busy={results.busy} more={results.more} /> : null}
      <Attribution text={found?.attribution ?? count?.attribution ?? null} />
    </>
  );
}

/** How many filaments match; nothing once the search has failed, since the banner says why. */
function resultCount(found: { total: number } | null, error: string | null): string {
  if (found) return counted(found.total, "filament", "filaments");
  return error ? "" : "Looking…";
}

type ResultsProps = { found: { total: number; cards: Card[] }; busy: boolean; more: () => Promise<void> };

/** The matching filaments, and a button for the next page while there are more. */
function Results({ found, busy, more }: ResultsProps) {
  if (found.total === 0) {
    return (
      <>
        <p className="quiet">No filament matches. Try fewer filters.</p>
        <StockChange>
          <NotInCatalog />
        </StockChange>
      </>
    );
  }
  return (
    <>
      <ul className="filament-cards">
        {found.cards.map((filament) => (
          <FilamentCard key={filament.id} filament={filament} />
        ))}
      </ul>
      {found.cards.length < found.total ? (
        <Button variant="secondary" className="show-more" disabled={busy} onClick={() => void more()}>
          Show more
        </Button>
      ) : null}
    </>
  );
}
