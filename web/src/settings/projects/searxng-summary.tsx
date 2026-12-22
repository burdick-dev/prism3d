import { missingEngines } from "../../projects/data/searxng";
import type { useSearxngEngines } from "../../projects/data/use-discover";
import { Banner, Button } from "../../ui";
import { requestLimit } from "./use-editor";
import type { useBuiltInCheck } from "./use-provider-check";

export type EnginesState = ReturnType<typeof useSearxngEngines>;
type Catalog = EnginesState["catalog"];
type Check = ReturnType<typeof useBuiltInCheck>;

type OverviewProps = {
  catalog: Catalog;
  check: Check;
  saved: boolean;
  choose: () => void;
  back: () => void;
};

function overviewSelection(catalog: Catalog) {
  const { data } = catalog;
  const selected = data?.selected ?? [];
  const missing = data ? missingEngines(data) : [];
  const unavailable = catalogUnavailable(catalog);
  const testable = selected.length > 0 && missing.length === 0 && !unavailable;
  return { selected, missing, unavailable, testable };
}

export function EngineOverview({ catalog, check, saved, choose, back }: OverviewProps) {
  const selection = overviewSelection(catalog);
  const { selected, missing, testable } = selection;
  return (
    <>
      <p className="quiet">
        Built in to this installation: no key and nothing to restart. Your engine selection only affects your searches,
        not which model communities are searched.
      </p>
      <dl className="provider-summary">
        <dt>Status</dt>
        <dd role="status">{connectionStatus(check, testable)}</dd>
        <dt>Search engines</dt>
        <dd>{selected.length ? selected.join(", ") : "None selected"}</dd>
      </dl>
      {missing.length > 0 && <Banner>Review your search engines. No longer available: {missing.join(", ")}.</Banner>}
      <CatalogNotice catalog={catalog} />
      <TestNotice check={check} />
      {saved && <p role="status">SearXNG engines saved.</p>}
      <p className="quiet">Every search is sent to each of these engines. A change applies to your next search.</p>
      <OverviewActions catalog={catalog} check={check} selection={selection} choose={choose} back={back} />
    </>
  );
}

function OverviewActions({
  catalog,
  check,
  selection,
  choose,
  back,
}: Omit<OverviewProps, "saved"> & { selection: ReturnType<typeof overviewSelection> }) {
  return (
    <div className="discover-settings-actions">
      <Button type="button" variant="secondary" disabled={!selection.testable || check.busy} onClick={check.test}>
        {check.result === "failed" ? "Retry" : "Test connection"}
      </Button>
      {selection.unavailable ? (
        <Button type="button" variant="secondary" disabled={catalog.isFetching} onClick={() => void catalog.refetch()}>
          Try again
        </Button>
      ) : (
        <Button type="button" variant="secondary" disabled={check.busy} onClick={choose}>
          {selection.selected.length ? "Change engines" : "Choose engines"}
        </Button>
      )}
      <Button type="button" variant="secondary" onClick={back}>
        Back to search providers
      </Button>
    </div>
  );
}

export function catalogUnavailable({ data, isError }: Catalog) {
  return isError || data?.available === null;
}

export function CatalogNotice({ catalog }: Pick<EnginesState, "catalog">) {
  if (catalog.isFetching) return <p role="status">Loading SearXNG engines…</p>;
  if (catalogUnavailable(catalog)) {
    return (
      <Banner code="catalog_unavailable">The engine list is unavailable. Your saved selection hasn’t changed.</Banner>
    );
  }
  return null;
}

function connectionStatus({ busy, result }: Check, testable: boolean) {
  if (busy) return "Checking…";
  if (!testable) return "Not ready";
  if (result === "failed") return "Installed · Not responding";
  if (!result || result === "rate-limited") return "Not checked yet";
  return result.partial ? "Partly available" : "Ready";
}

function TestNotice({ check: { busy, result } }: { check: Check }) {
  if (!result || busy) return null;
  if (result === "rate-limited") return <Banner code="rate_limited">{requestLimit}</Banner>;
  if (result === "failed" || !result.partial) return null;
  return (
    <p role="status">
      {result.failed_engines.length
        ? `Did not answer: ${result.failed_engines.join(", ")}.`
        : "Some engines did not answer."}{" "}
      Your saved selection hasn’t changed.
    </p>
  );
}
