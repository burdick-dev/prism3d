import { useId, useState } from "react";
import { Button } from "../ui";
import type { Community, SearchResult, SearchScope } from "./data/api";
import type { useDiscoverSearch } from "./data/use-discover";
import { ImportDownload } from "./library/import-download";
import { LIBRARY } from "./location";
import { ProjectLink } from "./project-link";
import { ResultThumbnail } from "./result-thumbnail";

type SearchViewProps = {
  submitted: SearchScope;
  communities: Community[];
  canImport: boolean;
  edit: () => void;
  searchAll: (query: string) => void;
};

export function SearchResults({ search, ...view }: SearchViewProps & { search: ReturnType<typeof useDiscoverSearch> }) {
  const { submitted, edit } = view;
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
  return <SearchMatches {...view} results={search.data.results} />;
}

function SearchMatches({
  results,
  submitted,
  communities,
  canImport,
  edit,
  searchAll,
}: SearchViewProps & { results: SearchResult[] }) {
  const { query } = submitted;
  if (!results.length) {
    return (
      <NoResults
        query={query}
        empty={emptySearch(submitted, communities)}
        edit={edit}
        searchAll={() => searchAll(query)}
      />
    );
  }
  return (
    <section className="project-results" aria-label="Search results">
      <header className="project-result-heading">
        <h2>Results for “{query}”</h2>
        <p role="status">
          {results.length} {results.length === 1 ? "result" : "results"}. Listings open in a separate window or tab.
        </p>
      </header>
      {results.map((result) => (
        <ResultCard key={result.url} result={result} canImport={canImport} />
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
        <ProjectLink className="project-chip" href={LIBRARY}>
          Go to Library
        </ProjectLink>
      </div>
    </section>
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
  empty,
  edit,
  searchAll,
}: {
  query: string;
  empty: ReturnType<typeof emptySearch>;
  edit: () => void;
  searchAll: () => void;
}) {
  return (
    <section className="card project-panel" aria-live="polite">
      <h2>{empty.title}</h2>
      <p>{empty.advice}</p>
      <p className="project-query">Search: “{query}”</p>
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

function ResultCard({ result, canImport }: { result: SearchResult; canImport: boolean }) {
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
      <div className="project-result-main">
        {result.thumbnail_url ? <ResultThumbnail key={result.thumbnail_url} src={result.thumbnail_url} /> : null}
        <div>
          <p className="project-label">{result.domain}</p>
          <h3 id={title}>{result.title}</h3>
          {result.snippet ? <p className="project-snippet">{result.snippet}</p> : null}
        </div>
      </div>
      <div className="project-result-actions">
        {canImport ? <ImportDownload result={result} /> : null}
        <a className={canImport ? "project-chip" : "project-open"} href={result.url} target="_blank" rel="noreferrer">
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
