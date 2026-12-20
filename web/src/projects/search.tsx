import { type FormEvent, useEffect, useRef, useState } from "react";
import { Button } from "../ui";
import type { Community, SearchProviderInfo, SearchScope, SearxngEngines } from "./data/api";
import { engineSetupIssue, type SearxngSetupIssue } from "./data/searxng";
import { type useDiscoverSearch, useSearxngCatalog } from "./data/use-discover";
import { SearchResults } from "./search-results";
import { SearxngSetup } from "./searxng-search-status";

export function Search({
  communities,
  providers,
  canImport,
  search,
}: {
  communities: Community[];
  providers: SearchProviderInfo[];
  canImport: boolean;
  search: ReturnType<typeof useDiscoverSearch>;
}) {
  const [input, setInput] = useState("");
  const [selected, setSelected] = useState(providers[0].id);
  const [excluded, setExcluded] = useState<string[]>([]);
  const field = useRef<HTMLInputElement>(null);
  const picker = useRef<HTMLSelectElement>(null);
  const provider = providers.find(({ id }) => id === selected) ?? providers[0];
  const { catalog, setup, notice } = useBuiltInStatus(provider.id === "searxng", search.engineIssue);
  const domains = communities.filter(({ domain }) => !excluded.includes(domain)).map(({ domain }) => domain);
  const query = input.trim();
  const submitted = search.scope;
  const ready = canSearch(search, query, domains, setup);
  const switchProvider = providers.length > 1 ? () => picker.current?.focus() : undefined;

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (ready) search.submit({ provider: provider.id, query, domains });
  }

  function searchAll({ query, provider }: SearchScope) {
    setInput(query);
    setExcluded([]);
    search.submit({ provider, query, domains: communities.map(({ domain }) => domain) });
  }

  function toggleSite(domain: string) {
    setExcluded((sites) => (sites.includes(domain) ? sites.filter((site) => site !== domain) : [...sites, domain]));
  }

  return (
    <>
      <form className="project-panel project-search" aria-label="Discover search" onSubmit={submit}>
        <div className="project-search-row">
          <input
            ref={field}
            type="search"
            aria-label="Search model sites"
            placeholder="Search model sites"
            value={input}
            onChange={(event) => setInput(event.target.value)}
          />
          <label className="project-search-provider">
            <span>Search with</span>
            <select
              aria-label="Search with"
              ref={picker}
              value={provider.id}
              onChange={(event) => setSelected(event.target.value)}
            >
              {providers.map(({ id, name }) => (
                <option key={id} value={id}>
                  {name}
                </option>
              ))}
            </select>
          </label>
          <Button type="submit" disabled={!ready}>
            Search
          </Button>
        </div>
        <p>{providerHint(provider, catalog)}</p>
        <SiteChips communities={communities} domains={domains} onToggle={toggleSite} />
      </form>
      {notice && <SearxngSetup issue={notice} switchProvider={switchProvider} />}
      {submitted ? (
        <SearchResults
          search={search}
          submitted={submitted}
          provider={providers.find(({ id }) => id === submitted.provider)?.name ?? submitted.provider}
          staged={provider.id === submitted.provider ? undefined : provider.name}
          communities={communities}
          canImport={canImport}
          edit={() => field.current?.focus()}
          switchProvider={switchProvider}
          searchAll={searchAll}
        />
      ) : null}
    </>
  );
}

function useBuiltInStatus(builtin: boolean, issue: ReturnType<typeof useDiscoverSearch>["engineIssue"]) {
  const { data: catalog, refetch } = useSearxngCatalog(builtin);
  useEffect(() => {
    if (builtin && issue) void refetch();
  }, [builtin, issue, refetch]);
  const setup = builtin ? engineSetupIssue(catalog) : undefined;
  // A submitted search with an engine issue already shows its own recovery.
  return { catalog, setup, notice: issue ? undefined : setup };
}

function canSearch(
  search: ReturnType<typeof useDiscoverSearch>,
  query: string,
  domains: string[],
  setup: SearxngSetupIssue | undefined,
) {
  // A new search can replace a pending continuation, but not another first page.
  const waitingForFirstPage = search.isPending && !search.matches;
  return !setup && query.length > 0 && domains.length > 0 && !waitingForFirstPage;
}

function providerHint(provider: SearchProviderInfo, catalog?: SearxngEngines | null) {
  if (provider.id !== "searxng") return `Uses your ${provider.name} key.`;
  if (!catalog) return "Built in · No key · Your query is sent to upstream search engines.";
  const { selected } = catalog;
  return selected.length
    ? `Built in · No key · Your query is sent to ${selected.join(", ")}.`
    : "Built in · No key · No search engines chosen yet.";
}

function SiteChips({
  communities,
  domains,
  onToggle,
}: {
  communities: Community[];
  domains: string[];
  onToggle: (domain: string) => void;
}) {
  return (
    <fieldset className="project-scope">
      <legend>Search in</legend>
      <div className="project-chips">
        {communities.map(({ domain, name }) => {
          const active = domains.includes(domain);
          return (
            <Button
              type="button"
              className="project-chip"
              key={domain}
              aria-pressed={active}
              onClick={() => onToggle(domain)}
            >
              {active ? <span aria-hidden="true">✓</span> : null}
              {name}
            </Button>
          );
        })}
      </div>
      <p role="status">
        {domains.length
          ? `${domains.length} selected. Communities are managed in Settings.`
          : "Select at least one community to search."}
      </p>
    </fieldset>
  );
}
