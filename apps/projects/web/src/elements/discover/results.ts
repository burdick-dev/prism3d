import { html, nothing } from "lit";
import type { DiscoverMatches, SearchIssue } from "../../discover/data";
import type { SubmittedSearch } from "../../discover/search";
import type { Community } from "../../settings/discover/api";
import { chip } from "./controls";
import type { ModelDetails } from "./details";
import {
  engineSetup,
  enginesChanged,
  providerSetup,
  type Recovery,
  retryActions,
  scopeTooLong,
  searchUnavailable,
} from "./feedback";
import { type ImportAction, resultCard } from "./gallery";

interface Results {
  readonly search: SubmittedSearch;
  readonly provider: string;
  readonly staged: string | undefined;
  readonly isDefault: boolean;
  readonly setupAlreadyShown: boolean;
  readonly communities: readonly Community[];
  readonly titlePrefix: string;
  readonly details: ModelDetails;
  readonly importAction: ImportAction;
  readonly failedThumbnails: ReadonlySet<string>;
  readonly thumbnailFailed: (src: string) => void;
  readonly recovery: Recovery;
  readonly edit: () => void;
  readonly broaden: () => void;
}

type SearchState = NonNullable<SubmittedSearch["state"]>;

export function submittedResults(view: Results) {
  const state = view.search.state;
  if (!state) return nothing;
  const { matches, status } = state;
  if (matches && (matches.results.length || matches.next_page)) return gallery(view, state, matches);
  if (status === "ready") return emptyResults(view, state, state.matches);
  if (status === "pending") return html`<p role="status">Searching model sites with ${view.provider}…</p>`;
  return issue(view, state, status);
}

function gallery(view: Results, state: SearchState, matches: DiscoverMatches) {
  const { provider, staged, details, importAction, titlePrefix, communities } = view;
  const { results, duplicates, partial, failed_engines } = matches;
  const { query, provider: providerId } = state.request.scope;
  const count = results.length;
  const notice = partialDetails(matches);
  return html`<section class="projects-discover-view-results" aria-label="Search results" data-provider=${providerId}>
    <header>
      <h2 class="projects-discover-view-headline">Results from ${provider} for “${query}”</h2>
      <p class="projects-discover-view-summary" role="status" aria-label="Loaded results" data-partial=${partial}
        data-duplicates=${duplicates} data-failed-engines=${(failed_engines ?? []).join(", ")}>
        ${count} ${count === 1 ? "result" : "results"} loaded${duplicates ? " · Duplicates removed" : ""}
        ${notice ? ` · ${notice}` : ""}
      </p>
      ${
        staged
          ? html`<p class="projects-discover-view-summary">${staged} is selected. Press Search to ask ${staged}.</p>`
          : nothing
      }
    </header>
    <div class="projects-discover-view-gallery">
      ${results.map((result, index) => {
        const thumbnail = result.thumbnail_url;
        return resultCard({
          result,
          titleId: `${titlePrefix}-${index}`,
          action: importAction,
          thumbnail: thumbnail && !view.failedThumbnails.has(thumbnail) ? thumbnail : undefined,
          thumbnailFailed: view.thumbnailFailed,
          preview: (trigger) => {
            const community = communities.find(({ domain }) => domain === result.domain)?.name ?? result.domain;
            details.open(result, provider, community, trigger);
          },
        });
      })}
    </div>
    ${continuation(view, state, matches)}
  </section>`;
}

function continuation(view: Results, state: SearchState, { next_page }: DiscoverMatches) {
  const { search, staged, provider, recovery } = view;
  const { status } = state;
  if (status === "search_unavailable" || status === "scope_too_long") {
    return html`<section class="projects-discover-view-panel">
      <p role="alert" data-error="more_failed">Could not load more from ${provider}. Your earlier matches are still here.</p>
      ${retryActions(() => search.retry(), recovery)}
    </section>`;
  }
  if (status !== "ready" && status !== "pending") return issue(view, state, status);
  if (!next_page) return html`<p class="projects-discover-view-summary" role="status">End of results</p>`;
  return html`<div class="projects-discover-view-actions">
    ${chip(status === "pending" ? "Loading more…" : "Load more", () => search.more(), status === "pending")}
    ${staged ? html`<p class="projects-discover-view-summary">More results will come from ${provider}.</p>` : nothing}
  </div>`;
}

function issue(view: Results, state: SearchState, status: SearchIssue) {
  const { search, provider, isDefault, setupAlreadyShown, recovery } = view;
  const { matches, request } = state;
  if (status === "signed_out") return nothing;
  if (status === "search_provider_setup_required") {
    return setupAlreadyShown ? nothing : providerSetup(provider, isDefault, recovery);
  }
  if (status === "searxng_engines_changed") return enginesChanged(matches, () => search.restart(), recovery);
  if (status === "scope_too_long") return scopeTooLong(request.scope.query, view.edit);
  if (status === "search_unavailable")
    return searchUnavailable(request.scope, provider, () => search.retry(), recovery);
  return engineSetup(status, recovery);
}

function partialDetails({ partial, failed_engines }: DiscoverMatches) {
  if (!partial) return undefined;
  return failed_engines?.length
    ? `Did not answer: ${failed_engines.join(", ")}. Results may be incomplete. Your saved engines are unchanged.`
    : "Some engines did not answer, so results may be incomplete.";
}

function emptyResults(view: Results, { request }: SearchState, matches: DiscoverMatches) {
  const { domains, query, provider } = request.scope;
  const canBroaden = view.communities.some(({ domain }) => !domains.includes(domain));
  const community = domains.length === 1 ? view.communities.find(({ domain }) => domain === domains[0]) : undefined;
  const title = canBroaden && community ? `No results from ${community.name}` : "No results found";
  const notice = partialDetails(matches);
  return html`<section class="projects-discover-view-panel projects-discover-view-card" aria-label="Search results" aria-live="polite"
    data-state="empty" data-provider=${provider}>
    <h2 class="projects-discover-view-headline">${title}</h2>
    <p>${canBroaden ? "Try a simpler search or look across all model sites." : "Try a simpler or different search."}</p>
    <p class="projects-discover-view-query">${view.provider}: “${query}”</p>
    ${notice ? html`<p data-partial="true">${notice}</p>` : nothing}
    <div class="projects-discover-view-actions">
      ${
        canBroaden
          ? html`<button type="button" class="projects-discover-view-primary" @click=${view.broaden}>Search all model sites</button>`
          : nothing
      }
      ${chip("Edit search", view.edit)}
    </div>
  </section>`;
}
