import { type FormEvent, useRef, useState } from "react";
import { Button } from "../ui";
import type { Community } from "./data/api";
import type { useDiscoverSearch } from "./data/use-discover";
import { SearchResults } from "./search-results";

export function Search({
  communities,
  canImport,
  search,
}: {
  communities: Community[];
  canImport: boolean;
  search: ReturnType<typeof useDiscoverSearch>;
}) {
  const [input, setInput] = useState("");
  const [excluded, setExcluded] = useState<string[]>([]);
  const field = useRef<HTMLInputElement>(null);
  const domains = communities.filter(({ domain }) => !excluded.includes(domain)).map(({ domain }) => domain);
  const scope = prepareSearch(input, domains, search.isPending);
  const submitted = search.variables;

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (scope) search.mutate(scope);
  }

  function searchAll(query: string) {
    setInput(query);
    setExcluded([]);
    search.mutate({ query, domains: communities.map(({ domain }) => domain) });
  }

  function toggleSite(domain: string) {
    setExcluded((sites) => (sites.includes(domain) ? sites.filter((site) => site !== domain) : [...sites, domain]));
  }

  function edit() {
    field.current?.focus();
  }

  return (
    <>
      <form className="project-panel project-search" aria-label="Discover search" onSubmit={submit}>
        {!submitted ? (
          <header>
            <p className="project-label">Discover</p>
            <h2>Find your next model</h2>
            <p>Search public model sites from one place. Results open on the original site.</p>
          </header>
        ) : null}
        <div className="project-search-row">
          <input
            ref={field}
            type="search"
            aria-label="Search model sites"
            placeholder="Search model sites"
            value={input}
            onChange={(event) => setInput(event.target.value)}
          />
          <Button type="submit" disabled={!scope}>
            Search
          </Button>
        </div>
        <SiteChips communities={communities} domains={domains} onToggle={toggleSite} />
      </form>
      {submitted ? (
        <SearchResults
          search={search}
          submitted={submitted}
          communities={communities}
          canImport={canImport}
          edit={edit}
          searchAll={searchAll}
        />
      ) : null}
    </>
  );
}

function prepareSearch(input: string, domains: string[], pending: boolean) {
  const query = input.trim();
  return query && domains.length > 0 && !pending ? { query, domains } : undefined;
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
