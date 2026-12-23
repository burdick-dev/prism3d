import { type ReactNode, useEffect, useId } from "react";
import { signInHere, useAccess } from "../../access";
import { isIngress } from "../../app-path";
import { Banner } from "../../ui";
import { ADD_SPOOL } from "../add-spool/add-spool";
import { counted } from "../data/format";
import { navigate, useArrivalFocus } from "../data/location";
import { getOnOrder, type OnOrderSpool } from "../data/on-order";
import { keys, refresh, useRead } from "../data/query";
import { catalogAddress, MY_SPOOLS, rememberSearch } from "../data/remembered-search";
import { getUsedUp, type UsedUpSpool } from "../data/spool-changes";
import { CUSTOM_SPOOL } from "../data/spool-details";
import {
  filtered,
  outOfStock,
  type SpoolFilters,
  spoolFiltersFrom,
  spoolSearchOf,
  viewCounts,
} from "../data/spool-filters";
import type { Shelf } from "../data/spools";
import { useNarrow } from "../data/use-narrow";
import { useShelf } from "../data/use-spools";
import { Attribution, Sections, StockChange } from "../frame";
import { useStandaloneFilament } from "../host";
import { IMPORT_SPOOLS } from "../import/import";
import { InfoTip } from "../info-tip";
import { Link } from "../link";
import { ChipRows } from "./chip-rows";
import { CountTiles } from "./counts";
import { SpoolGroups } from "./group";
import { OnOrder } from "./on-order";
import { ShowRow } from "./show-row";
import { Suggested } from "./suggested";
import { UsedUp } from "./used-up";
import "./my-spools.css";
import "./onboarding.css";

export { MY_SPOOLS } from "../data/remembered-search";

/** What the search matches, as its ⓘ says. */
const SEARCHES = "Search by color, brand, filament, place, code, store or purchase order number.";

function emptyInventory({ counts }: Shelf) {
  return counts.spools === 0 && counts.used_up === 0 && counts.on_order === 0;
}

/** The spools you have, grouped by filament, with how much is left of each (#123 step 5.2). */
export function MySpools({ search }: { search: string }) {
  const filters = spoolFiltersFrom(search);
  const narrow = useNarrow();
  const { shelf, error } = useShelf();
  const standalone = useStandaloneFilament();
  const guest = useAccess().role === "guest";
  const guestView = standalone && guest;
  const heading = useArrivalFocus<HTMLHeadingElement>();
  useEffect(() => rememberSearch(MY_SPOOLS, search), [search]);

  let inventory: ReactNode = <Inventory shelf={shelf} filters={filters} narrow={narrow} guestView={guestView} />;
  if (standalone && !guest && !outOfStock(filters) && !error) {
    if (!shelf) inventory = null;
    else if (emptyInventory(shelf)) inventory = <FirstRun />;
  }
  return (
    <>
      <header className="filament-header spools-header">
        <div>
          <h1 ref={heading} tabIndex={-1}>
            Filament
          </h1>
          {guestView ? (
            <p>Viewing as a guest. You can look through spools and places, but not change them.</p>
          ) : narrow ? null : (
            <p>Your spools, where they are, and how much is left.</p>
          )}
        </div>
        <InventoryActions guestView={guestView} narrow={narrow} />
      </header>
      <Sections current="My spools" />
      {error ? <Banner code="spools_unread">{error}</Banner> : null}
      {inventory}
      {!shelf && !error ? (
        <p className="quiet" aria-live="polite">
          Loading…
        </p>
      ) : null}
      <Attribution text={shelf?.attribution ?? null} />
    </>
  );
}

function InventoryActions({ guestView, narrow }: { guestView: boolean; narrow: boolean }) {
  if (guestView) {
    if (isIngress()) return null;
    return (
      <a className="pill secondary" href={signInHere()}>
        Sign in
      </a>
    );
  }
  return (
    <StockChange>
      <SpoolsActions narrow={narrow} />
    </StockChange>
  );
}

function FirstRun() {
  return (
    <section className="card spool-start" aria-labelledby="spool-start-title">
      <h2 id="spool-start-title">Start your filament inventory</h2>
      <p>
        Add your first spool from the catalog, import a list you already keep, or add one by hand. You can set up
        shelves and dryers later in Places.
      </p>
      <Link href={catalogAddress()}>Browse catalog</Link>
      <Link href={IMPORT_SPOOLS}>Import spools</Link>
      <Link href={CUSTOM_SPOOL}>Add a custom spool</Link>
    </section>
  );
}

type InventoryProps = { shelf: Shelf | null; filters: SpoolFilters; narrow: boolean; guestView: boolean };

function Inventory({ shelf, filters, narrow, guestView }: InventoryProps) {
  const usedUp = useRead<UsedUpSpool[]>(keys.usedUp, getUsedUp);
  const onOrder = useRead<OnOrderSpool[]>(keys.onOrder, getOnOrder);
  const tip = useId();
  const change = (next: Partial<SpoolFilters>, replace = false) =>
    navigate(MY_SPOOLS + spoolSearchOf({ ...filters, ...next }), replace);
  return (
    <>
      <StockChange>
        <Suggested onLinked={() => refresh(keys.shelf)} />
      </StockChange>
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
        {shelf ? <ChipRows shelf={shelf} filters={filters} change={change} narrow={narrow} /> : null}
      </div>
      {shelf ? (
        <ShowRow
          counts={viewCounts(shelf.groups, { usedUp: usedUp.value ?? [], onOrder: onOrder.value ?? [] }, filters)}
          filters={filters}
          narrow={narrow}
          change={change}
        />
      ) : null}
      {filters.used ? <UsedUp narrow={narrow} spools={usedUp.value} error={usedUp.error} filters={filters} /> : null}
      {filters.ordered ? <OnOrder spools={onOrder.value} error={onOrder.error} filters={filters} /> : null}
      {shelf && !outOfStock(filters) ? <Groups shelf={shelf} filters={filters} guestView={guestView} /> : null}
    </>
  );
}

function Groups({ shelf, filters, guestView }: { shelf: Shelf; filters: SpoolFilters; guestView: boolean }) {
  if (shelf.counts.spools === 0) {
    return (
      <div className="empty">
        <p>You have no spools yet.</p>
        {!guestView && <Link href={catalogAddress()}>Find a filament in the catalog to add one</Link>}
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
      <SpoolGroups groups={groups} />
    </>
  );
}

/** Bring in spools: from another app's export, or Add a spool, which offers an invoice or the catalog. */
function SpoolsActions({ narrow }: { narrow: boolean }) {
  return (
    <div className="spools-actions">
      {narrow ? null : (
        <Link className="pill secondary" href={IMPORT_SPOOLS}>
          Import spools
        </Link>
      )}
      <Link className="pill primary" href={ADD_SPOOL}>
        {narrow ? "+ Add" : "Add a spool"}
      </Link>
    </div>
  );
}
