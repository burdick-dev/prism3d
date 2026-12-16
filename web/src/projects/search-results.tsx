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
  if (search.isPending) return <p role="status">Searching model sites…</p>;
  if (search.isError) {
    return (
      <section className="card project-panel">
        <div role="alert">
          <h2>Web search is unavailable</h2>
          <p>Your search is still here. Try again or go back to Library.</p>
          <p className="project-query">Search: “{submitted.query}”</p>
        </div>
        <div className="project-chips">
          <Button type="button" onClick={() => search.mutate(submitted)}>
            Try again
          </Button>
          <a className="project-chip" href={LIBRARY}>
            Go to Library
          </a>
        </div>
      </section>
    );
  }
  const results = search.data?.results.filter((result) => isWebLink(result.url)) ?? [];
  if (!results.length) {
    return <NoResults submitted={submitted} communities={communities} edit={edit} searchAll={searchAll} />;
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

function NoResults({
  submitted,
  communities,
  edit,
  searchAll,
}: {
  submitted: SearchScope;
  communities: Community[];
  edit: () => void;
  searchAll: (query: string) => void;
}) {
  const narrower = submitted.domains.length < communities.length;
  const site = communities.find(({ domain }) => submitted.domains.length === 1 && submitted.domains[0] === domain);
  return (
    <section className="card project-panel" aria-live="polite">
      <h2>{narrower && site ? `No results from ${site.name}` : "No results found"}</h2>
      <p>{narrower ? "Try a simpler search or look across all model sites." : "Try a simpler or different search."}</p>
      <p className="project-query">Search: “{submitted.query}”</p>
      <div className="project-chips">
        {narrower ? (
          <Button type="button" onClick={() => searchAll(submitted.query)}>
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

function isWebLink(value: string) {
  const url = URL.parse(value);
  return url && (url.protocol === "http:" || url.protocol === "https:") && !url.username && !url.password;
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
