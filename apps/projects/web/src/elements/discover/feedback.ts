import { html, nothing } from "lit";
import type { EngineSetupIssue } from "../../discover/data";
import { banner } from "../../screen/ui";
import type { DiscoverSettings } from "../../settings/discover/api";
import { chip } from "./controls";

export interface Recovery {
  readonly settings: string;
  readonly switchProvider?: (() => void) | undefined;
}

export function settingsNotice(stale: boolean, canRetry: boolean, retry: () => void) {
  return html`<section class="discover-panel">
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
  return html`<section class="discover-panel discover-card">
    <h2 class="discover-headline">Discover needs a search provider</h2>
    <p>${
      replace
        ? "Replace your saved API key to use Discover search again."
        : "Connect a search provider in Settings → Library."
    }</p>
    <a class="discover-primary" href=${href}>Open Library settings</a>
  </section>`;
}

export function providerSetup(name: string, isDefault: boolean, recovery: Recovery) {
  return html`<section class="discover-panel">
    <div role="alert" data-error="search_provider_setup_required">
      <h2 class="discover-headline">${isDefault ? "Your default provider can’t be used" : `${name} can’t be used`}</h2>
      <p>Setup needed. ${isDefault ? `${name} is your default, but its` : "Its"} saved connection can’t be used.
        Nothing else is searched in its place. Your query and sites are kept.</p>
    </div>
    <div class="discover-actions">
      <a class="discover-chip" href=${`${recovery.settings}#discover-default-provider`}>Open search settings</a>
      ${switchAction(recovery)}
    </div>
  </section>`;
}

export function engineSetup(issue: EngineSetupIssue, recovery: Recovery) {
  const missing = issue === "searxng_engines_missing";
  return html`<section class="discover-panel">
    <div role="alert" data-error=${issue}>
      <h2 class="discover-headline">${missing ? "Review your search engines" : "Choose search engines to start"}</h2>
      <p>${
        missing
          ? "One or more saved search engines are no longer available. Review your selection before searching."
          : "Built-in search is installed but you haven’t chosen which engines it uses."
      } Your query and sites are kept.</p>
    </div>
    <div class="discover-actions">
      <a class="discover-chip" href=${`${recovery.settings}#searxng-engines`}>
        ${missing ? "Review search engines" : "Choose search engines"}
      </a>
      ${switchAction(recovery)}
    </div>
  </section>`;
}

export function switchAction({ switchProvider }: Recovery) {
  return switchProvider ? chip("Switch provider", switchProvider) : nothing;
}

export function retryActions(retry: () => void, recovery: Recovery) {
  return html`<div class="discover-actions">
    ${chip("Try again", retry)}
    ${
      recovery.switchProvider
        ? switchAction(recovery)
        : html`<a class="discover-chip" href=${recovery.settings}>Open Library settings</a>`
    }
  </div>`;
}
