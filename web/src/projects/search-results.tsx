import { useId, useState } from "react";
import { Button } from "../ui";
import type { Community, SearchResult, SearchScope } from "./data/api";
import type { useDiscoverSearch } from "./data/use-discover";
import { LIBRARY } from "./sections";

export function SearchResults({
  search,
  submitted,
  communities,
  edit,
  searchAll,
}: {
  search: ReturnType<typeof useDiscoverSearch>;
  submitted: SearchScope;
  communities: Community[];
  edit: () => void;
  searchAll: (query: string) => void;
}) {
  if (search.isError) {
    return <SearchUnavailable query={submitted.query} retry={() => search.mutate(submitted)} />;
  }
  if (!search.isSuccess) return <p role="status">Searching model sites…</p>;
  if (search.data.kind === "scope_too_long") {
    return (
      <section className="card project-panel">
        <div role="alert">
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
  const { results } = search.data;
  if (!results.length) {
    return (
      <NoResults
        submitted={submitted}
        communities={communities}
        edit={edit}
        searchAll={() => searchAll(submitted.query)}
      />
    );
  }
  return (
    <section className="project-results" aria-label="Search results">
      <header className="project-result-heading">
        <h2>Results for “{submitted.query}”</h2>
        <p role="status">
          {results.length} {results.length === 1 ? "result" : "results"}. Opens the original site in a new tab.
        </p>
      </header>
      {results.map((result) => (
        <ResultCard key={result.url} result={result} />
      ))}
    </section>
  );
}

function SearchUnavailable({ query, retry }: { query: string; retry: () => void }) {
  return (
    <section className="card project-panel">
      <div role="alert">
        <h2>Web search is unavailable</h2>
        <p>Your search is still here. Try again or go back to Library.</p>
        <p className="project-query">Search: “{query}”</p>
      </div>
      <div className="project-chips">
        <Button type="button" onClick={retry}>
          Try again
        </Button>
        <a className="project-chip" href={LIBRARY}>
          Go to Library
        </a>
      </div>
    </section>
  );
}

function NoResults({
  submitted,
  communities,
  edit,
  searchAll,
}: {
  submitted: SearchScope;
  communities: Community[];
  edit: () => void;
  searchAll: () => void;
}) {
  const canBroaden = submitted.domains.length < communities.length;
  const onlyDomain = submitted.domains.length === 1 ? submitted.domains[0] : undefined;
  const site = canBroaden ? communities.find(({ domain }) => onlyDomain === domain) : undefined;
  return (
    <section className="card project-panel" aria-live="polite">
      <h2>{site ? `No results from ${site.name}` : "No results found"}</h2>
      <p>
        {canBroaden ? "Try a simpler search or look across all model sites." : "Try a simpler or different search."}
      </p>
      <p className="project-query">Search: “{submitted.query}”</p>
      <div className="project-chips">
        {canBroaden ? (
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

function ResultCard({ result }: { result: SearchResult }) {
  const title = useId();
  const [copyStatus, setCopyStatus] = useState("");

  async function copy() {
    try {
      await navigator.clipboard.writeText(result.url);
      setCopyStatus("Source link copied.");
    } catch {
      setCopyStatus("Could not copy the source link.");
    }
  }

  return (
    <article className="card project-result" aria-labelledby={title}>
      <div>
        <p className="project-label">{result.domain}</p>
        <h3 id={title}>{result.title}</h3>
        {result.snippet ? <p className="project-snippet">{result.snippet}</p> : null}
      </div>
      <div className="project-result-actions">
        <a className="project-open" href={result.url} target="_blank" rel="noreferrer">
          Open on site <span aria-hidden="true">↗</span>
        </a>
        <Button type="button" className="project-chip" onClick={() => void copy()}>
          Copy source link
        </Button>
        <p role="status">{copyStatus}</p>
      </div>
    </article>
  );
}
