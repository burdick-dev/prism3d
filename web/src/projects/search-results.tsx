import { useRef } from "react";
import { useMasonry } from "../masonry";
import { Button } from "../ui";
import type { Community, SearchScope } from "./data/api";
import type { DiscoverMatches, useDiscoverSearch } from "./data/use-discover";
import { ProviderSetup } from "./provider-search-status";
import { ResultCard } from "./result-card";
import { partialDetails, SearxngChanged, SearxngSetup } from "./searxng-search-status";

type SearchViewProps = {
  search: ReturnType<typeof useDiscoverSearch>;
  submitted: SearchScope;
  provider: string;
  staged?: string | undefined;
  setupBlocked: boolean;
  isDefault: boolean;
  communities: Community[];
  canImport: boolean;
  edit: () => void;
  switchProvider?: (() => void) | undefined;
  searchAll: (submitted: SearchScope) => void;
};

export function SearchResults(view: SearchViewProps) {
  const { search, submitted, edit, provider, communities, searchAll } = view;
  const { matches } = search;
  if (!matches) return <FirstPageStatus {...view} />;
  const { results, next_page, partial, failed_engines } = matches;
  if (!results.length && !next_page) {
    return (
      <NoResults
        query={submitted.query}
        provider={provider}
        partial={partialDetails(partial, failed_engines)}
        empty={emptySearch(submitted, communities)}
        edit={edit}
        searchAll={() => searchAll(submitted)}
      />
    );
  }
  return <Gallery {...view} matches={matches} />;
}

function FirstPageStatus(view: SearchViewProps) {
  const { search, submitted, edit, provider, setupBlocked, isDefault, switchProvider } = view;
  if (setupBlocked) return null;
  if (search.needsProviderSetup)
    return <ProviderSetup name={provider} isDefault={isDefault} switchProvider={switchProvider} />;
  if (search.engineIssue) return <EngineIssue {...view} />;
  if (search.isError) return <SearchUnavailable {...view} />;
  if (!search.tooLong) return <p role="status">Searching model sites with {provider}…</p>;
  return (
    <section className="card project-panel">
      <div role="alert" data-error="scope_too_long">
        <h2>Search scope is too long</h2>
        <p>Shorten your query or select fewer communities, then search again.</p>
        <p className="project-query">Search: “{submitted.query}”</p>
      </div>
      <Button type="button" className="project-chip" onClick={edit}>
        Edit search
      </Button>
    </section>
  );
}

function Gallery({ matches, ...view }: SearchViewProps & { matches: DiscoverMatches }) {
  const { submitted, provider, staged, communities, canImport } = view;
  const grid = useRef<HTMLDivElement>(null);
  useMasonry(grid, matches.results.map(({ url }) => url).join("\n"));
  return (
    <section className="project-results" aria-label="Search results">
      <header className="discover-heading">
        <h2>
          Results from {provider} for “{submitted.query}”
        </h2>
        <ResultSummary matches={matches} />
        {staged ? (
          <p>
            {staged} is selected. Press Search to ask {staged}.
          </p>
        ) : null}
      </header>
      <div ref={grid} className="discover-gallery">
        {matches.results.map((result) => (
          <ResultCard
            key={result.url}
            result={result}
            canImport={canImport}
            provider={provider}
            community={communities.find(({ domain }) => domain === result.domain)?.name ?? result.domain}
          />
        ))}
      </div>
      <Continuation {...view} />
    </section>
  );
}

function ResultSummary({ matches }: { matches: DiscoverMatches }) {
  const { results, duplicates, partial, failed_engines } = matches;
  const notice = partialDetails(partial, failed_engines);
  return (
    <p role="status" data-partial={partial}>
      {results.length} {results.length === 1 ? "result" : "results"} loaded
      {duplicates ? " · Duplicates removed" : null}
      {notice ? ` · ${notice}` : null}
    </p>
  );
}

function Continuation(view: SearchViewProps) {
  const { search, provider, staged, switchProvider, setupBlocked, isDefault } = view;
  if (setupBlocked) return null;
  if (search.needsProviderSetup)
    return <ProviderSetup name={provider} isDefault={isDefault} switchProvider={switchProvider} />;
  if (search.engineIssue) return <EngineIssue {...view} />;
  if (!search.matches?.next_page) {
    return (
      <p className="quiet" role="status">
        End of results
      </p>
    );
  }
  if (search.isError || search.tooLong) {
    return (
      <div className="project-panel">
        <p role="alert" data-error="more_failed">
          Could not load more from {provider}. Your earlier matches are still here.
        </p>
        <Recovery retry={search.retry} switchProvider={switchProvider} />
      </div>
    );
  }
  return <LoadMore search={search} provider={provider} staged={staged} />;
}

function EngineIssue({ search, switchProvider }: SearchViewProps) {
  const { engineIssue, matches, restart } = search;
  if (engineIssue === "searxng_engines_changed") {
    return <SearxngChanged matches={matches} restart={restart} switchProvider={switchProvider} />;
  }
  return engineIssue ? <SearxngSetup issue={engineIssue} switchProvider={switchProvider} /> : null;
}

function LoadMore({ search, provider, staged }: Pick<SearchViewProps, "search" | "provider" | "staged">) {
  return (
    <div className="project-chips">
      <Button type="button" className="project-chip" disabled={search.isPending} onClick={search.loadMore}>
        {search.isPending ? "Loading more…" : "Load more"}
      </Button>
      {staged && <p className="quiet">More results will come from {provider}.</p>}
    </div>
  );
}

function SearchUnavailable({ submitted, provider, search, switchProvider }: SearchViewProps) {
  const builtin = submitted.provider === "searxng";
  return (
    <section className="project-panel">
      <div role="alert">
        <h2>{builtin ? "Built-in search" : provider} isn’t responding</h2>
        <p>{provider} did not answer. Your query and sites are kept.</p>
        <p className="project-query">Search: “{submitted.query}”</p>
      </div>
      <Recovery retry={search.retry} switchProvider={switchProvider} />
    </section>
  );
}

function Recovery({ retry, switchProvider }: { retry: () => void; switchProvider?: (() => void) | undefined }) {
  return (
    <div className="project-chips">
      <Button className="project-chip" type="button" onClick={retry}>
        Try again
      </Button>
      {switchProvider ? (
        <Button className="project-chip" type="button" onClick={switchProvider}>
          Switch provider
        </Button>
      ) : (
        <a className="project-chip" href="/settings?category=projects">
          Open Library settings
        </a>
      )}
    </div>
  );
}

function emptySearch(submitted: SearchScope, communities: Community[]) {
  if (submitted.domains.length >= communities.length) {
    return { title: "No results found", advice: "Try a simpler or different search.", canBroaden: false };
  }
  const [only] = submitted.domains;
  const community = submitted.domains.length === 1 ? communities.find(({ domain }) => domain === only) : undefined;
  return {
    title: community ? `No results from ${community.name}` : "No results found",
    advice: "Try a simpler search or look across all model sites.",
    canBroaden: true,
  };
}

function NoResults({
  query,
  provider,
  partial,
  empty,
  edit,
  searchAll,
}: {
  query: string;
  provider: string;
  partial?: string | undefined;
  empty: ReturnType<typeof emptySearch>;
  edit: () => void;
  searchAll: () => void;
}) {
  return (
    <section className="card project-panel" aria-live="polite">
      <h2>{empty.title}</h2>
      <p>{empty.advice}</p>
      <p className="project-query">
        {provider}: “{query}”
      </p>
      {partial && <p>{partial}</p>}
      <div className="project-chips">
        {empty.canBroaden ? (
          <Button type="button" onClick={searchAll}>
            Search all model sites
          </Button>
        ) : null}
        <Button type="button" className="project-chip" onClick={edit}>
          Edit search
        </Button>
      </div>
    </section>
  );
}
