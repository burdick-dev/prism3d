import { type FormEvent, useRef, useState } from "react";
import { Button } from "../ui";
import type { Community } from "./data/api";
import { useDiscoverSearch } from "./data/use-discover";
import { SearchResults } from "./search-results";

const examples = ["Snap-fit enclosure", "Cable organizer", "Articulated dinosaur", "Caliper holder"];

export function Search({ communities }: { communities: Community[] }) {
  const [input, setInput] = useState("");
  const [excluded, setExcluded] = useState<string[]>([]);
  const field = useRef<HTMLInputElement>(null);
  const search = useDiscoverSearch();
  const domains = communities.filter(({ domain }) => !excluded.includes(domain)).map(({ domain }) => domain);
  const submitted = search.variables;

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const query = input.trim();
    if (query && domains.length && !search.isPending) search.mutate({ query, domains });
  }

  function searchAll(query: string) {
    setInput(query);
    setExcluded([]);
    search.mutate({ query, domains: communities.map(({ domain }) => domain) });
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
          <Button type="submit" disabled={!input.trim() || !domains.length || search.isPending}>
            Search
          </Button>
        </div>
        <SiteChips communities={communities} excluded={excluded} onChange={setExcluded} />
      </form>
      {submitted ? (
        <SearchResults
          search={search}
          submitted={submitted}
          communities={communities}
          edit={() => field.current?.focus()}
          searchAll={searchAll}
        />
      ) : (
        <section className="card project-panel">
          <h2>Try a search</h2>
          <p>Pick an example or describe the part you need.</p>
          <div className="project-chips">
            {examples.map((example) => (
              <Button
                type="button"
                className="project-chip"
                key={example}
                onClick={() => {
                  setInput(example);
                  field.current?.focus();
                }}
              >
                {example}
              </Button>
            ))}
          </div>
        </section>
      )}
    </>
  );
}

function SiteChips({
  communities,
  excluded,
  onChange,
}: {
  communities: Community[];
  excluded: string[];
  onChange: (excluded: string[]) => void;
}) {
  const selected = communities.filter(({ domain }) => !excluded.includes(domain)).length;
  return (
    <fieldset className="project-scope">
      <legend>Search in</legend>
      <div className="project-chips">
        {communities.map(({ domain, name }) => {
          const active = !excluded.includes(domain);
          return (
            <Button
              type="button"
              className="project-chip"
              key={domain}
              aria-pressed={active}
              onClick={() => onChange(active ? [...excluded, domain] : excluded.filter((site) => site !== domain))}
            >
              {active ? <span aria-hidden="true">✓</span> : null}
              {name}
            </Button>
          );
        })}
      </div>
      <p role="status">
        {selected
          ? `${selected} selected. Communities are managed in Settings.`
          : "Select at least one community to search."}
      </p>
    </fieldset>
  );
}
