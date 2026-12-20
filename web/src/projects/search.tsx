import { type FormEvent, useEffect, useRef, useState } from "react";
import { Button } from "../ui";
import type { Community, DiscoverSettings, SearchScope, SearxngEngines } from "./data/api";
import { providerName, visitProvider } from "./data/provider";
import type { useDiscoverSearch, useSearxngCatalog } from "./data/use-discover";
import { ProviderSetup } from "./provider-search-status";
import { SearchProviderPicker } from "./search-provider-picker";
import { SearchResults } from "./search-results";
import { SearxngSetup } from "./searxng-search-status";

type SearchProps = {
  settings: DiscoverSettings;
  initial: string;
  catalog: ReturnType<typeof useSearxngCatalog>;
  canImport: boolean;
  search: ReturnType<typeof useDiscoverSearch>;
};

export function Search({ settings, initial, catalog, canImport, search }: SearchProps) {
  const { communities } = settings;
  const [input, setInput] = useState("");
  const [selected, setSelected] = useState(initial);
  const [excluded, setExcluded] = useState<string[]>([]);
  const [pickerOpen, setPickerOpen] = useState(false);
  const field = useRef<HTMLInputElement>(null);
  const picker = useRef<HTMLButtonElement>(null);
  const { data: engines, refetch } = catalog;
  const engineIssue = search.engineIssue;
  useEffect(() => {
    if (engineIssue) void refetch();
  }, [engineIssue, refetch]);
  const status = visitProvider(settings, engines, selected, search.blockedProviders);
  const { name, isDefault, available } = status;
  const domains = communities.filter(({ domain }) => !excluded.includes(domain)).map(({ domain }) => domain);
  const query = input.trim();
  const ready = canSearch(search, query, domains, status);
  const switchProvider = status.canSwitch ? () => setPickerOpen(true) : undefined;

  function closePicker() {
    setPickerOpen(false);
    picker.current?.focus();
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!ready) return;
    if (pickerOpen) closePicker();
    search.submit({ provider: selected, query, domains });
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
          <button
            ref={picker}
            type="button"
            className="project-chip project-search-provider"
            aria-label={pickerLabel(name, isDefault)}
            aria-expanded={pickerOpen}
            aria-controls={pickerOpen ? "discover-provider-picker" : undefined}
            onClick={() => setPickerOpen(!pickerOpen)}
          >
            {name} <span aria-hidden="true">▾</span>
          </button>
          <Button type="submit" disabled={!ready}>
            Search
          </Button>
        </div>
        <p>{providerHint(selected, name, engines, status)}</p>
        <SiteChips communities={communities} domains={domains} onToggle={toggleSite} />
      </form>
      {pickerOpen && (
        <SearchProviderPicker
          choices={settings.providers}
          available={available}
          loadingEngines={catalog.isLoading}
          selected={selected}
          saved={settings.default_provider}
          onSelect={setSelected}
          close={closePicker}
        />
      )}
      <SetupNotice status={status} engineIssue={engineIssue} switchProvider={switchProvider} />
      <SubmittedResults
        {...{ search, status, settings, selected, canImport, switchProvider, searchAll }}
        edit={() => field.current?.focus()}
      />
    </>
  );
}

function pickerLabel(name: string, saved: boolean) {
  return `Search with: ${name}${saved ? ", your default" : ""}`;
}

type ProviderStatus = ReturnType<typeof visitProvider>;

function SetupNotice({
  status,
  engineIssue,
  switchProvider,
}: {
  status: ProviderStatus;
  engineIssue: SearchProps["search"]["engineIssue"];
  switchProvider?: () => void;
}) {
  if (status.needsSetup) {
    return <ProviderSetup name={status.name} isDefault={status.isDefault} switchProvider={switchProvider} />;
  }
  return status.engines && !engineIssue ? (
    <SearxngSetup issue={status.engines} switchProvider={switchProvider} />
  ) : null;
}

function SubmittedResults({
  search,
  status,
  selected,
  settings,
  ...actions
}: Pick<SearchProps, "search" | "settings" | "canImport"> & {
  status: ProviderStatus;
  selected: string;
  switchProvider?: () => void;
  edit: () => void;
  searchAll: (scope: SearchScope) => void;
}) {
  const submitted = search.scope;
  if (!submitted) return null;
  const provider =
    settings.providers.find(({ id }) => id === submitted.provider)?.name ?? providerName(submitted.provider);
  const sameProvider = selected === submitted.provider;
  return (
    <SearchResults
      {...actions}
      search={search}
      submitted={submitted}
      provider={provider}
      staged={sameProvider ? undefined : status.name}
      setupBlocked={sameProvider && status.needsSetup}
      isDefault={submitted.provider === settings.default_provider}
      communities={settings.communities}
    />
  );
}

function canSearch(
  search: ReturnType<typeof useDiscoverSearch>,
  query: string,
  domains: string[],
  { needsSetup, engines }: Pick<ProviderStatus, "needsSetup" | "engines">,
) {
  // A new search can replace a pending continuation, but not another first page.
  const waitingForFirstPage = search.isPending && !search.matches;
  return !needsSetup && !engines && query.length > 0 && domains.length > 0 && !waitingForFirstPage;
}

function providerHint(
  id: string,
  name: string,
  catalog: SearxngEngines | null | undefined,
  { isDefault, needsSetup }: { isDefault: boolean; needsSetup: boolean },
) {
  if (needsSetup) return `${isDefault ? "Your default provider · " : ""}Its saved connection can’t be used.`;
  if (id !== "searxng") return `Uses your ${name} key.`;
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
