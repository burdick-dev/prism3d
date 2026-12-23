import { html, nothing } from "lit";
import type { DiscoverMatches, EngineSetupIssue, SearchScope } from "../../discover/data";
import { signInHref } from "../../screen/navigation";
import { projectsIngress } from "../../screen/owner";
import { banner } from "../../screen/ui";
import type { DiscoverSettings } from "../../settings/discover/api";
import { chip } from "./controls";

export interface Recovery {
  readonly settings: string;
  readonly switchProvider?: (() => void) | undefined;
}

export function signInNotice(page: Document) {
  const ingress = Boolean(projectsIngress(page));
  return html`<section class="projects-discover-view-panel">
    ${banner(ingress ? "Discover requires a verified profile." : "Sign in to use Discover.", "signed_out")}
    ${ingress ? nothing : html`<a class="projects-discover-view-primary" href=${signInHref(page)}>Sign in</a>`}
  </section>`;
}

export function settingsNotice(stale: boolean, canRetry: boolean, retry: () => void) {
  return html`<section class="projects-discover-view-panel">
    ${banner(
      stale ? "Discover settings may be out of date." : "Discover settings are unavailable.",
      stale ? "settings_stale" : "settings_unavailable",
    )}
    ${canRetry ? chip("Try again", retry) : nothing}
  </section>`;
}

export function setup(settings: DiscoverSettings, href: string) {
  const replace = settings.providers.some(
    ({ key_needs_replacement, key_refused }) => key_needs_replacement || key_refused,
  );
  return html`<section class="projects-discover-view-panel projects-discover-view-card">
    <h2 class="projects-discover-view-headline">Discover needs a search provider</h2>
    <p>${
      replace
        ? "Replace your saved API key to use Discover search again."
        : "Connect a search provider in Settings → Library."
    }</p>
    <a class="projects-discover-view-primary" href=${href}>Open Library settings</a>
  </section>`;
}

export function providerSetup(name: string, isDefault: boolean, recovery: Recovery) {
  return html`<section class="projects-discover-view-panel">
    <div role="alert" data-error="search_provider_setup_required">
      <h2 class="projects-discover-view-headline">${isDefault ? "Your default provider can’t be used" : `${name} can’t be used`}</h2>
      <p>Setup needed. ${isDefault ? `${name} is your default, but its` : "Its"} saved connection can’t be used.
        Nothing else is searched in its place. Your query and sites are kept.</p>
    </div>
    <div class="projects-discover-view-actions">
      <a class="projects-discover-view-chip" href=${`${recovery.settings}#discover-default-provider`}>Open search settings</a>
      ${switchAction(recovery)}
    </div>
  </section>`;
}

export function engineSetup(issue: EngineSetupIssue, recovery: Recovery) {
  const missing = issue === "searxng_engines_missing";
  return html`<section class="projects-discover-view-panel">
    <div role="alert" data-error=${issue}>
      <h2 class="projects-discover-view-headline">${missing ? "Review your search engines" : "Choose search engines to start"}</h2>
      <p>${
        missing
          ? "One or more saved search engines are no longer available. Review your selection before searching."
          : "Built-in search is installed but you haven’t chosen which engines it uses."
      } Your query and sites are kept.</p>
    </div>
    <div class="projects-discover-view-actions">
      <a class="projects-discover-view-chip" href=${`${recovery.settings}#searxng-engines`}>
        ${missing ? "Review search engines" : "Choose search engines"}
      </a>
      ${switchAction(recovery)}
    </div>
  </section>`;
}

export function enginesChanged(matches: DiscoverMatches | undefined, restart: () => void, recovery: Recovery) {
  const engines = matches?.searxng_engines ?? [];
  return html`<section class="projects-discover-view-panel">
    <p role="alert" data-error="searxng_engines_changed" data-engines=${engines.join(", ")}>
      Your search engines changed.
      ${
        engines.length
          ? `These results are from a search using ${engines.join(", ")}, so no more are added to them.`
          : matches && "Your earlier results are still here."
      }
    </p>
    <div class="projects-discover-view-actions">${chip("Search again", restart)} ${switchAction(recovery)}</div>
  </section>`;
}

export function scopeTooLong(query: string, edit: () => void) {
  return html`<section class="projects-discover-view-panel projects-discover-view-card">
    <div role="alert" data-error="scope_too_long">
      <h2 class="projects-discover-view-headline">Search scope is too long</h2>
      <p>Shorten your query or select fewer communities, then search again.</p>
      <p class="projects-discover-view-query">Search: “${query}”</p>
    </div>
    ${chip("Edit search", edit)}
  </section>`;
}

export function searchUnavailable(scope: SearchScope, provider: string, retry: () => void, recovery: Recovery) {
  return html`<section class="projects-discover-view-panel">
    <div role="alert" data-error="search_unavailable">
      <h2 class="projects-discover-view-headline">${scope.provider === "searxng" ? "Built-in search" : provider} isn’t responding</h2>
      <p>${provider} did not answer. Your query and sites are kept.</p>
      <p class="projects-discover-view-query">Search: “${scope.query}”</p>
    </div>
    ${retryActions(retry, recovery)}
  </section>`;
}

function switchAction({ switchProvider }: Recovery) {
  return switchProvider ? chip("Switch provider", switchProvider) : nothing;
}

export function retryActions(retry: () => void, recovery: Recovery) {
  return html`<div class="projects-discover-view-actions">
    ${chip("Try again", retry)}
    ${
      recovery.switchProvider
        ? switchAction(recovery)
        : html`<a class="projects-discover-view-chip" href=${recovery.settings}>Open Library settings</a>`
    }
  </div>`;
}
