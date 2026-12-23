import { ResourceController, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { syncSelects } from "../../catalog/presentation";
import { counted } from "../../data/format";
import { focusArrival, navigate } from "../../data/location";
import type { OnOrderSpool } from "../../data/on-order";
import { catalogAddress, MY_SPOOLS, rememberSearch } from "../../data/remembered-search";
import type { UsedUpSpool } from "../../data/spool-changes";
import {
  filtered,
  outOfStock,
  type SpoolFilters,
  spoolFiltersFrom,
  spoolSearchOf,
  viewCounts,
} from "../../data/spool-filters";
import type { Shelf } from "../../data/spools";
import { attribution, sections, stockChange } from "../../frame";
import { access, capabilities } from "../../host";
import { infoTip } from "../../info-tip";
import { link } from "../../link";
import { Menu } from "../../menu";
import { chipRows } from "../../my-spools/chip-rows";
import { type Change, countTiles } from "../../my-spools/counts";
import { spoolGroups } from "../../my-spools/group";
import { SpoolGroupLayout } from "../../my-spools/group-layout";
import { firstRun, inventoryHeader } from "../../my-spools/header";
import { onOrder } from "../../my-spools/on-order";
import { onOrderResource, shelfResource, spoolRead, usedUpResource } from "../../my-spools/resources";
import { showRow } from "../../my-spools/show-row";
import { suggestedLinks } from "../../my-spools/suggested";
import { loadingSpools, usedUp } from "../../my-spools/used-up";
import { banner, NarrowViewport, uniqueId } from "../../ui";
import "./my-spools.css";

const emptyInventory = ({ counts }: Shelf) => !counts.spools && !counts.used_up && !counts.on_order;
const SEARCHES = "Search by color, brand, filament, place, code, store or purchase order number.";

class FilamentMySpools extends LitElement {
  static override properties = { search: { type: String } };
  declare search: string;
  private readonly shelf = new ResourceController<Shelf>(this);
  private readonly usedUp = new ResourceController<UsedUpSpool[]>(this);
  private readonly onOrder = new ResourceController<OnOrderSpool[]>(this);
  private readonly viewport = new NarrowViewport(this);
  private readonly menu = new Menu(this);
  private readonly sectionId = uniqueId("my-spools");
  private readonly tipId = uniqueId("spool-search-tip");
  private selected: string[] | null = null;
  private session: Session | null = null;
  private showLists = false;

  constructor() {
    super();
    this.search = "";
    new SpoolGroupLayout(this);
  }

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    this.selected = null;
    super.disconnectedCallback();
  }

  private get filters(): SpoolFilters {
    const filters = spoolFiltersFrom(this.search);
    return !capabilities().printers && filters.in === "printers" ? { ...filters, in: null } : filters;
  }

  private get onboarding() {
    const { value, error } = spoolRead(this.shelf.value);
    if (capabilities().product !== "filament" || access().role === "guest" || outOfStock(this.filters) || error)
      return false;
    return !value ? "loading" : emptyInventory(value) ? "start" : false;
  }

  protected override willUpdate(changed: ReadonlyMap<PropertyKey, unknown>) {
    const runtime = runtimeFor(this.ownerDocument);
    if (runtime.session !== this.session) {
      this.session = runtime.session;
      this.selected = null;
    }
    if (!this.hasUpdated) this.shelf.use(runtime, shelfResource);
    if (changed.has("search")) {
      rememberInventorySearch(this.search);
      if (!this.filters.ordered) this.selected = null;
    }
    this.bindLists(runtime);
  }

  private bindLists(runtime: ReturnType<typeof runtimeFor>) {
    const showLists = !this.onboarding;
    if (showLists !== this.showLists) {
      this.showLists = showLists;
      this.usedUp.use(runtime, showLists ? usedUpResource : undefined);
      this.onOrder.use(runtime, showLists ? onOrderResource : undefined);
    }
  }

  protected override updated() {
    syncSelects(this);
    focusArrival(this.querySelector("h1"), true);
  }

  protected override render() {
    const { value: shelf, error } = spoolRead(this.shelf.value);
    const narrow = this.viewport.value;
    const guestView = capabilities().product === "filament" && access().role === "guest";
    const onboarding = this.onboarding;
    return html`
      ${inventoryHeader(guestView, narrow)}
      ${sections("My spools")}
      ${error ? banner(shelf ? `${error} The list shown may be out of date.` : error, "spools_unread") : nothing}
      ${onboarding === "start" ? firstRun(`${this.sectionId}-start`) : onboarding === "loading" ? nothing : this.inventory(shelf, guestView)}
      ${!shelf && !error ? loadingSpools() : nothing}
      ${attribution(shelf?.attribution ?? null)}
    `;
  }

  private inventory(shelf: Shelf | null, guestView: boolean) {
    const filters = this.filters;
    const narrow = this.viewport.value;
    const used = spoolRead(this.usedUp.value);
    const ordered = spoolRead(this.onOrder.value);
    const change: Change = (next, replace = false) =>
      navigate(MY_SPOOLS + spoolSearchOf({ ...filters, ...next }), replace);
    return html`
      ${stockChange(suggestedLinks())}
      ${shelf ? countTiles(shelf.counts, filters, change) : nothing}
      ${this.tools(shelf, filters, change)}
      ${shelf ? showRow(viewCounts(shelf.groups, { usedUp: used.value ?? [], onOrder: ordered.value ?? [] }, filters), filters, narrow, change) : nothing}
      ${filters.used ? usedUp({ narrow, spools: used.value, error: used.error, filters, id: `${this.sectionId}-used` }) : nothing}
      ${
        filters.ordered
          ? onOrder({
              spools: ordered.value,
              error: ordered.error,
              filters,
              id: `${this.sectionId}-ordered`,
              selection: {
                selected: this.selected,
                select: (next) => {
                  this.selected = next;
                  this.requestUpdate();
                },
              },
            })
          : nothing
      }
      ${shelf && !outOfStock(filters) ? groups(shelf, filters, guestView) : nothing}
    `;
  }

  private tools(shelf: Shelf | null, filters: SpoolFilters, change: Change) {
    return html`<div class="spool-tools filament-my-spools-filter-row">
      <span class="spool-search filament-my-spools-search">
        <input class="filament-search filament-my-spools-search-input" type="search" aria-label="Find a spool"
          aria-describedby=${this.tipId} placeholder="Find a spool" .value=${filters.q}
          @input=${(event: Event) => {
            if (event.currentTarget instanceof HTMLInputElement) change({ q: event.currentTarget.value }, true);
          }}>
        ${infoTip("What you can search by", SEARCHES, this.tipId)}
      </span>
      ${shelf ? chipRows({ shelf, filters, change }, this.viewport.value, this.menu) : nothing}
    </div>`;
  }
}

function rememberInventorySearch(search: string) {
  const params = new URLSearchParams(search);
  if (!capabilities().printers && params.get("in") === "printers") params.delete("in");
  rememberSearch(MY_SPOOLS, params.size ? `?${params}` : "");
}

function groups(shelf: Shelf, filters: SpoolFilters, guestView: boolean) {
  if (!shelf.counts.spools)
    return html`<div class="empty">
    <p>You have no spools yet.</p>
    ${!guestView ? link(catalogAddress(), "Find a filament in the catalog to add one") : nothing}
  </div>`;
  const matching = filtered(shelf.groups, filters);
  const count = matching.reduce((sum, group) => sum + group.spools.length, 0);
  return html`<p class="filament-inventory-visually-hidden" aria-live="polite">${counted(count, "spool", "spools")}</p>
    ${!matching.length ? html`<p class="quiet">No spool matches. Try another search.</p>` : nothing}
    ${spoolGroups(matching, "filament-my-spools")}`;
}

export const element = FilamentMySpools;
