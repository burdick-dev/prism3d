import { html, nothing } from "lit";
import type { providerChoices } from "../../discover/providers";
import type { Community, Engines } from "../../settings/discover/api";

export function chip(label: string, run: () => void, disabled = false) {
  return html`<button type="button" class="projects-discover-view-chip" ?disabled=${disabled} @click=${run}>${label}</button>`;
}

interface SearchControls {
  readonly input: string;
  readonly providers: ReturnType<typeof providerChoices>;
  readonly catalog: Engines | null | undefined;
  readonly communities: readonly Community[];
  readonly domains: readonly string[];
  readonly ready: boolean;
  readonly onInput: (value: string) => void;
  readonly onProvider: (provider: string) => void;
  readonly onToggle: (domain: string, selected: boolean) => void;
  readonly submit: () => void;
}

export function searchForm(controls: SearchControls) {
  const { active, choices } = controls.providers;
  if (!active) return nothing;
  return html`<form class="projects-discover-view-panel projects-discover-view-search" aria-label="Discover search" @submit=${(
    event: SubmitEvent,
  ) => {
    event.preventDefault();
    if (controls.ready) controls.submit();
  }}>
    <div class="projects-discover-view-search-row">
      <input type="search" class="projects-discover-view-search-field" aria-label="Search model sites"
        placeholder="Search model sites" .value=${controls.input}
        @input=${(event: Event) => {
          if (event.currentTarget instanceof HTMLInputElement) controls.onInput(event.currentTarget.value);
        }}>
      <div class="projects-discover-view-provider">
        <select class="projects-discover-view-provider-select" aria-label="Search with" @change=${(event: Event) => {
          if (event.currentTarget instanceof HTMLSelectElement) controls.onProvider(event.currentTarget.value);
        }}>
          ${choices.map(
            ({ id, label, usable }) =>
              html`<option value=${id} .selected=${id === active.id} ?disabled=${!usable}>${label}</option>`,
          )}
        </select>
      </div>
      <button type="submit" class="projects-discover-view-primary" ?disabled=${!controls.ready}>Search</button>
    </div>
    <p>${providerHint(active, controls.catalog)}</p>
    ${communitiesPicker(controls)}
  </form>`;
}

function providerHint(
  { id, name, isDefault, usable }: NonNullable<SearchControls["providers"]["active"]>,
  catalog?: Engines | null,
) {
  if (id !== "searxng" || (isDefault && !usable)) {
    if (!usable) return `${isDefault ? "Your default provider · " : ""}Its saved connection can’t be used.`;
    return `Uses your ${name} key.`;
  }
  if (!catalog) return "Built in · No key · Your query is sent to upstream search engines.";
  return catalog.selected.length
    ? `Built in · No key · Your query is sent to ${catalog.selected.join(", ")}.`
    : "Built in · No key · No search engines chosen yet.";
}

function communitiesPicker({ communities, domains, onToggle }: SearchControls) {
  return html`<details class="projects-discover-view-communities" @keydown=${dismissChoices} @focusout=${blurChoices}>
    <summary class="projects-discover-view-chip projects-discover-view-communities-toggle">
      Search in <span aria-live="polite">· ${domains.length} selected</span>
    </summary>
    <fieldset class="projects-discover-view-sites">
      <legend class="projects-discover-view-sites-legend">Communities</legend>
      ${communities.map(
        ({ domain, name }) => html`<label class="projects-discover-view-site">
          <input type="checkbox" .checked=${domains.includes(domain)} @change=${(event: Event) => {
            if (event.currentTarget instanceof HTMLInputElement) onToggle(domain, event.currentTarget.checked);
          }}>
          ${name}
        </label>`,
      )}
      <p>${domains.length ? "Communities are managed in Settings." : "Select at least one community to search."}</p>
    </fieldset>
  </details>`;
}

function dismissChoices(event: KeyboardEvent) {
  const { currentTarget } = event;
  if (event.key !== "Escape" || !(currentTarget instanceof HTMLDetailsElement) || !currentTarget.open) return;
  event.preventDefault();
  event.stopPropagation();
  currentTarget.open = false;
  currentTarget.querySelector("summary")?.focus();
}

function blurChoices(event: FocusEvent) {
  const { currentTarget, relatedTarget } = event;
  if (
    currentTarget instanceof HTMLDetailsElement &&
    relatedTarget instanceof Node &&
    !currentTarget.contains(relatedTarget)
  )
    currentTarget.open = false;
}
