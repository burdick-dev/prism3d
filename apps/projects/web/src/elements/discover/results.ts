import { html, nothing } from "lit";
import { repeat } from "lit/directives/repeat.js";
import { type DiscoverMatches, isEngineIssue } from "../../discover/data";
import type { SubmittedSearch } from "../../discover/search";
import type { Community } from "../../settings/discover/api";
import { chip } from "./controls";
import type { ModelDetails } from "./details";
import { engineSetup, providerSetup, type Recovery, retryActions, switchAction } from "./feedback";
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
  if (matches && status === "ready") return emptyResults(view, state, matches);
  if (status === "pending") return html`<p role="status">Searching model sites with ${view.provider}…</p>`;
  return issue(view, state);
}

function gallery(view: Results, state: SearchState, matches: DiscoverMatches) {
  const { provider, staged, details, importAction, titlePrefix, communities } = view;
  const { results, duplicates, partial, failed_engines } = matches;
  const { query, provider: providerId } = state.request.scope;
  const count = results.length;
  const notice = partialDetails(matches);
  return html`<section class="discover-results" aria-label="Search results" data-provider=${providerId}>
    <header class="discover-heading">
      <h2 class="discover-headline">Results from ${provider} for “${query}”</h2>
      <p class="discover-summary" role="status" aria-label="Loaded results" data-partial=${partial}
        data-duplicates=${duplicates} data-failed-engines=${(failed_engines ?? []).join(", ")}>
        ${count} ${count === 1 ? "result" : "results"} loaded${duplicates ? " · Duplicates removed" : ""}
        ${notice ? ` · ${notice}` : ""}
      </p>
      ${staged ? html`<p class="discover-summary">${staged} is selected. Press Search to ask ${staged}.</p>` : nothing}
    </header>
    <div class="discover-gallery">
      ${repeat(
        results,
        ({ url }) => url,
        (result, index) =>
          resultCard(result, `${titlePrefix}-${index}`, importAction, (trigger) => {
            const community = communities.find(({ domain }) => domain === result.domain)?.name ?? result.domain;
            details.open(result, provider, community, trigger);
          }),
      )}
    </div>
    ${continuation(view, state, matches)}
  </section>`;
}

function continuation(view: Results, state: SearchState, { next_page }: DiscoverMatches) {
  const { search, staged, provider, recovery } = view;
  const { status } = state;
  if (status === "search_unavailable" || status === "scope_too_long") {
    return html`<section class="discover-panel">
      <p role="alert" data-error="more_failed">Could not load more from ${provider}. Your earlier matches are still here.</p>
      ${retryActions(() => search.retry(), recovery)}
    </section>`;
  }
  if (status !== "ready" && status !== "pending") return issue(view, state);
  if (!next_page) return html`<p class="discover-summary" role="status">End of results</p>`;
  return html`<div class="discover-actions">
    ${chip(status === "pending" ? "Loading more…" : "Load more", () => search.more(), status === "pending")}
    ${staged ? html`<p class="discover-summary">More results will come from ${provider}.</p>` : nothing}
  </div>`;
}

function issue(view: Results, state: SearchState) {
  const { search, provider, isDefault, setupAlreadyShown, recovery } = view;
  const { status, matches, request } = state;
  if (status === "search_provider_setup_required") {
    return setupAlreadyShown ? nothing : providerSetup(provider, isDefault, recovery);
  }
  if (isEngineIssue(status)) {
    if (status !== "searxng_engines_changed") return engineSetup(status, recovery);
    const engines = matches?.searxng_engines ?? [];
    return html`<section class="discover-panel">
      <p role="alert" data-error=${status} data-engines=${engines.join(", ")}>
        Your search engines changed.
        ${
          engines.length
            ? `These results are from a search using ${engines.join(", ")}, so no more are added to them.`
            : matches && "Your earlier results are still here."
        }
      </p>
      <div class="discover-actions">${chip("Search again", () => search.restart())} ${switchAction(recovery)}</div>
    </section>`;
  }
  if (status === "scope_too_long") {
    return html`<section class="discover-panel discover-card">
      <div role="alert" data-error=${status}>
        <h2 class="discover-headline">Search scope is too long</h2>
        <p>Shorten your query or select fewer communities, then search again.</p>
        <p class="discover-query">Search: “${request.scope.query}”</p>
      </div>
      ${chip("Edit search", view.edit)}
    </section>`;
  }
  return html`<section class="discover-panel">
    <div role="alert" data-error=${status}>
      <h2 class="discover-headline">${request.scope.provider === "searxng" ? "Built-in search" : provider} isn’t responding</h2>
      <p>${provider} did not answer. Your query and sites are kept.</p>
      <p class="discover-query">Search: “${request.scope.query}”</p>
    </div>
    ${retryActions(() => search.retry(), recovery)}
  </section>`;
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
  return html`<section class="discover-panel discover-card" aria-label="Search results" aria-live="polite"
    data-state="empty" data-provider=${provider}>
    <h2 class="discover-headline">${title}</h2>
    <p>${canBroaden ? "Try a simpler search or look across all model sites." : "Try a simpler or different search."}</p>
    <p class="discover-query">${view.provider}: “${query}”</p>
    ${notice ? html`<p data-partial="true">${notice}</p>` : nothing}
    <div class="discover-actions">
      ${
        canBroaden
          ? html`<button type="button" class="discover-primary" @click=${view.broaden}>Search all model sites</button>`
          : nothing
      }
      ${chip("Edit search", view.edit)}
    </div>
  </section>`;
}
