import { type BrowserRuntime, ResourceController, type Session } from "@prism3d/shared/runtime";
import type { ReactiveControllerHost } from "lit";
import { type Card, filtersFrom, type Page, searchFilaments } from "../data/catalog";
import { keys, readValue, resource } from "../data/query";

type Found = { total: number; cards: Card[]; attribution: string | null };
type Visit = { search: string; locale: string; key: string };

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
  private visit: Visit | undefined;

  constructor(private readonly host: ReactiveControllerHost) {}

  use(runtime: BrowserRuntime | undefined, search: string, locale: string) {
    const session = runtime?.session ?? null;
    const key = JSON.stringify([locale, search]);
    if (this.runtime === runtime && this.session === session && this.visit?.key === key) return;
    this.discardFrom(0);
    this.runtime = runtime;
    this.session = session;
    const visit: Visit = { search, locale, key };
    this.visit = visit;
    const shown = session ? revealed.get(session)?.get(key) : undefined;
    for (const offset of shown ?? [0]) this.open(offset, visit);
  }

  private discardFrom(offset: number) {
    for (const [start, page] of this.pages) {
      if (start < offset) continue;
      page.use(undefined, undefined);
      this.host.removeController(page);
      this.pages.delete(start);
    }
  }

  private open(offset: number, { search, locale }: Visit) {
    const page = new ResourceController<Page>(this.host);
    this.pages.set(offset, page);
    page.use(
      this.runtime,
      resource(
        [...keys.catalog, "search", search, offset, locale],
        (context) => searchFilaments(filtersFrom(search), offset, context, locale),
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
    const visit = this.visit;
    if (!visit || !found || this.busy || found.cards.length >= found.total) return;
    const offset = found.cards.length;
    const existing = this.pages.get(offset);
    if (existing) {
      existing.retry();
      return;
    }
    // A refresh can change the last page's length. Offsets past that boundary no longer join it.
    this.discardFrom(offset);
    this.open(offset, visit);
    if (this.session) rememberOffsets(this.session, visit.key, [...this.pages.keys()]);
    this.host.requestUpdate();
  }
}
