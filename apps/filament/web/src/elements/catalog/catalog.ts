import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { notInCatalog } from "../../add-spool/not-in-catalog";
import { filamentCard } from "../../catalog/card";
import { filterLists, filterRows } from "../../catalog/filters";
import { CatalogLocale } from "../../catalog/locale";
import { syncSelects } from "../../catalog/presentation";
import { CatalogResults } from "../../catalog/results";
import { type Filters, filtersFrom, getOverview, type Overview, searchOf } from "../../data/catalog";
import { counted, thousands } from "../../data/format";
import { focusArrival, navigate } from "../../data/location";
import { keys, readValue, resource } from "../../data/query";
import { CATALOG, rememberSearch } from "../../data/remembered-search";
import { attribution, sections } from "../../frame";
import { banner, NarrowViewport } from "../../ui";
import "./catalog.css";

const overviewRead = resource([...keys.catalog, "overview"], getOverview, { staleTime: Infinity });

class FilamentCatalog extends LitElement {
  static override properties = { search: { type: String } };
  declare search: string;
  private readonly overview = new ResourceController<Overview>(this);
  private readonly results = new CatalogResults(this);
  private readonly viewport = new NarrowViewport(this);
  private readonly locale = new CatalogLocale(this);

  constructor() {
    super();
    this.search = "";
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changed: ReadonlyMap<PropertyKey, unknown>) {
    const runtime = runtimeFor(this.ownerDocument);
    if (!this.hasUpdated) this.overview.use(runtime, overviewRead);
    if (changed.has("search")) {
      rememberSearch(CATALOG, this.search);
    }
    this.results.use(runtime, searchOf(filtersFrom(this.search)), this.locale.value);
  }

  protected override updated() {
    syncSelects(this);
    focusArrival(this.querySelector("h1"), true);
  }

  protected override render() {
    const filters = filtersFrom(this.search);
    const { value: overview, error } = readValue(this.overview.value);
    const { found, error: resultsError } = this.results;
    const failure = error ?? resultsError;
    const narrow = this.viewport.value;
    const change = (next: Partial<Filters>, replace = false) =>
      navigate(CATALOG + searchOf({ ...filters, ...next }), replace);

    return html`
      <header class="filament-header">
        <h1 class="filament-catalog-heading" tabindex="-1">Filament</h1>
        ${overview ? html`<p class="filament-catalog-heading-note">Every filament in the Open Filament Database: ${thousands(overview.filament_count)} from ${thousands(overview.brand_count)} brands.</p>` : nothing}
      </header>
      ${sections("Catalog")}
      <input class="filament-search filament-catalog-search" type="search" aria-label="Search the catalog"
        placeholder=${narrow && overview ? `Search ${thousands(overview.filament_count)} filaments` : "Search filaments, brands and colors"}
        .value=${filters.q} @input=${(event: Event) => {
          if (event.currentTarget instanceof HTMLInputElement) change({ q: event.currentTarget.value }, true);
        }}>
      ${overview ? (narrow ? filterLists(overview, filters, change) : filterRows(overview, filters, change)) : nothing}
      <div class="result-bar filament-catalog-results">
        <p class="filament-catalog-result-count" aria-live="polite">${found ? counted(found.total, "filament", "filaments") : resultsError ? "" : "Looking…"}</p>
      </div>
      ${failure ? banner(found ? `${failure} The results shown may be out of date.` : failure, "catalog_unread") : nothing}
      ${found ? this.cards(found) : nothing}
      ${attribution(found?.attribution ?? overview?.attribution ?? null)}
    `;
  }

  private cards(found: NonNullable<CatalogResults["found"]>) {
    if (found.total === 0) {
      return html`<p class="quiet">No filament matches. Try fewer filters.</p>
        ${notInCatalog()}`;
    }
    return html`<ul class="filament-cards filament-catalog-cards">${found.cards.map(filamentCard)}</ul>
      ${
        found.cards.length < found.total
          ? html`<button type="button" class="pill secondary show-more filament-catalog-more" ?disabled=${this.results.busy}
            @click=${() => this.results.more()}>Show more</button>`
          : nothing
      }`;
  }
}

export const element = FilamentCatalog;
