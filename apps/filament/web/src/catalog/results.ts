import { type BrowserRuntime, ResourceController, type Session } from "@prism3d/shared/runtime";
import type { ReactiveControllerHost } from "lit";
import { type Card, filtersFrom, type Page, searchFilaments } from "../data/catalog";
import { keys, readValue, resource } from "../data/query";

type Found = { total: number; cards: Card[]; attribution: string | null };

/** The offsets a person revealed. The runtime still owns every answer and its freshness. */
const revealed = new WeakMap<Session, Map<string, number[]>>();
const REMEMBERED_SEARCHES = 32;

function rememberOffsets(session: Session, search: string, offsets: number[]) {
  const visits = revealed.get(session) ?? new Map<string, number[]>();
  visits.delete(search);
  visits.set(search, offsets);
  if (visits.size > REMEMBERED_SEARCHES) {
    const oldest = visits.keys().next().value;
    if (oldest !== undefined) visits.delete(oldest);
  }
  revealed.set(session, visits);
}

export class CatalogResults {
  private readonly pages = new Map<number, ResourceController<Page>>();
  private runtime: BrowserRuntime | undefined;
  private session: Session | null = null;
  private search = "";

  constructor(private readonly host: ReactiveControllerHost) {}

  use(runtime: BrowserRuntime | undefined, search: string) {
    const session = runtime?.session ?? null;
    if (this.runtime === runtime && this.session === session && this.search === search && this.pages.size > 0) return;
    for (const page of this.pages.values()) {
      page.use(undefined, undefined);
      this.host.removeController(page);
    }
    this.pages.clear();
    this.runtime = runtime;
    this.session = session;
    this.search = search;
    const shown = session ? revealed.get(session)?.get(search) : undefined;
    for (const offset of shown ?? [0]) this.open(offset);
  }

  private open(offset: number) {
    const search = this.search;
    const page = new ResourceController<Page>(this.host);
    this.pages.set(offset, page);
    page.use(
      this.runtime,
      resource(
        [...keys.catalog, "search", search, offset],
        (context) => searchFilaments(filtersFrom(search), offset, context),
        {
          staleTime: Infinity,
          reportRefreshing: true,
        },
      ),
    );
  }

  get found(): Found | null {
    const first = readValue(this.pages.get(0)?.value).value;
    if (!first) return null;
    const cards: Card[] = [];
    for (const [offset, page] of this.pages) {
      const value = readValue(page.value).value;
      if (!value || offset !== cards.length || (offset > 0 && offset >= first.total)) break;
      cards.push(...value.filaments);
    }
    return { total: first.total, cards, attribution: first.attribution };
  }

  get error() {
    for (const page of this.pages.values()) {
      const { error } = readValue(page.value);
      if (error) return error;
    }
    return null;
  }

  get busy() {
    return [...this.pages.values()].some(
      ({ value }) =>
        value === undefined || value.status === "loading" || (value.status === "ready" && value.refreshing),
    );
  }

  more() {
    const found = this.found;
    if (!found || this.busy || found.cards.length >= found.total) return;
    const offset = found.cards.length;
    const existing = this.pages.get(offset);
    if (existing) {
      existing.retry();
      return;
    }
    // A refresh can change the last page's length. Offsets past that boundary no longer join it.
    for (const [start, page] of this.pages) {
      if (start < offset) continue;
      page.use(undefined, undefined);
      this.host.removeController(page);
      this.pages.delete(start);
    }
    this.open(offset);
    if (this.session) rememberOffsets(this.session, this.search, [...this.pages.keys()]);
    this.host.requestUpdate();
  }
}
