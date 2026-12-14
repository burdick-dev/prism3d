import { useId, useState } from "react";
import { Banner } from "../../ui";
import { Chip } from "../catalog/filters";
import { counted } from "../data/format";
import { navigate, useArrivalFocus } from "../data/location";
import { filtered, type SpoolFilters, spoolFiltersFrom, spoolSearchOf } from "../data/spool-filters";
import { type Counts, groupKey, type Shelf } from "../data/spools";
import { useNarrow } from "../data/use-narrow";
import { useShelf } from "../data/use-spools";
import { Attribution, Sections } from "../frame";
import { InfoTip } from "../info-tip";
import { Link } from "../link";
import { ChipRows } from "./chip-rows";
import { type Change, CountTiles, everySpool, showsEverySpool } from "./counts";
import { SpoolGroup } from "./group";
import { Suggested } from "./suggested";
import { UsedUp } from "./used-up";
import "./my-spools.css";

export const MY_SPOOLS = "/filament/spools";

/** What the search matches, as its ⓘ says. */
const SEARCHES = "Search by color, brand, filament, place, code, store or purchase order number.";

/** The spools you have, grouped by filament, with how much is left of each (#123 step 5.2). */
export function MySpools({ search }: { search: string }) {
  const filters = spoolFiltersFrom(search);
  const narrow = useNarrow();
  const [revision, setRevision] = useState(0);
  const { shelf, error } = useShelf(revision);
  const heading = useArrivalFocus<HTMLHeadingElement>();
  const tip = useId();
  const change = (next: Partial<SpoolFilters>, replace = false) =>
    navigate(MY_SPOOLS + spoolSearchOf({ ...filters, ...next }), replace);
  return (
    <>
      <header className="filament-header spools-header">
        <div>
          <h1 ref={heading} tabIndex={-1}>
            Filament
          </h1>
          {narrow ? null : <p>Your spools, where they are, and how much is left.</p>}
        </div>
        <div className="spools-actions">
          {narrow ? null : (
            <Link className="pill secondary" href="/filament/import">
              Import spools
            </Link>
          )}
          <Link className="pill primary" href="/filament/catalog">
            {narrow ? "+ Add" : "Add a spool"}
          </Link>
        </div>
      </header>
      <Sections current="My spools" />
      {error ? <Banner>{error}</Banner> : null}
      <Suggested onLinked={() => setRevision((current) => current + 1)} />
      {shelf ? <CountTiles counts={shelf.counts} filters={filters} change={change} /> : null}
      <div className="spool-tools">
        <span className="spool-search">
          <input
            className="filament-search"
            type="search"
            aria-label="Find a spool"
            aria-describedby={tip}
            placeholder="Find a spool"
            value={filters.q}
            onChange={(event) => change({ q: event.target.value }, true)}
          />
          <InfoTip id={tip} label="What you can search by" text={SEARCHES} />
        </span>
        {/* Used up lists every used-up spool, so it has no chips to narrow it. */}
        {shelf && !narrow && !filters.used ? <ChipRows shelf={shelf} filters={filters} change={change} /> : null}
      </div>
      {shelf ? <View counts={shelf.counts} filters={filters} narrow={narrow} change={change} /> : null}
      {filters.used ? <UsedUp narrow={narrow} /> : null}
      {shelf && !filters.used ? <Groups shelf={shelf} filters={filters} /> : null}
      {!shelf && !error ? (
        <p className="quiet" aria-live="polite">
          Loading…
        </p>
      ) : null}
      <Attribution text={shelf?.attribution ?? null} />
    </>
  );
}

/** Spools, running low, or used up (Figma 155:2520; shorter on a phone, 161:3002). */
function View({
  counts,
  filters,
  narrow,
  change,
}: {
  counts: Counts;
  filters: SpoolFilters;
  narrow: boolean;
  change: Change;
}) {
  const label = (text: string, count: number) => (narrow ? `${text} ${count}` : `${text} · ${count}`);
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset's legend cannot sit beside its controls in a row.
    <div className="spool-view" role="group" aria-label="Show">
      {narrow ? null : <span>Show</span>}
      <Chip on={showsEverySpool(filters)} onClick={() => change(everySpool)}>
        {label("Spools", counts.spools)}
      </Chip>
      <Chip on={filters.low} onClick={() => change({ low: true, used: false, in: null })}>
        {label(narrow ? "Low" : "Running low", counts.running_low)}
      </Chip>
      <Chip on={filters.used} onClick={() => change({ used: true, low: false, in: null })}>
        {label("Used up", counts.used_up)}
      </Chip>
    </div>
  );
}

function Groups({ shelf, filters }: { shelf: Shelf; filters: SpoolFilters }) {
  if (shelf.counts.spools === 0) {
    return (
      <div className="empty">
        <p>You have no spools yet.</p>
        <Link href="/filament/catalog">Find a filament in the catalog to add one</Link>
      </div>
    );
  }
  const groups = filtered(shelf.groups, filters);
  const shown = groups.reduce((sum, group) => sum + group.spools.length, 0);
  return (
    <>
      <p className="visually-hidden" aria-live="polite">
        {counted(shown, "spool", "spools")}
      </p>
      {groups.length === 0 ? <p className="quiet">No spool matches. Try another search.</p> : null}
      <div className="spool-groups">
        {groups.map((group) => (
          <SpoolGroup key={groupKey(group)} group={group} />
        ))}
      </div>
    </>
  );
}
