import type { Mutation } from "@prism3d/shared/runtime";
import type { ListingResult } from "../screen/navigation";
import { json, projectsOwner } from "../screen/owner";
import { discoveryPreview, webUrl } from "../screen/web-url";

export type SearchResult = Readonly<ListingResult>;

export interface SearchScope {
  readonly provider: string;
  readonly query: string;
  readonly domains: string[];
  readonly page?: number;
}

interface SearchPage {
  readonly results: SearchResult[];
  readonly next_page: number | null;
  readonly partial: boolean;
  readonly searxng_revision?: string;
  readonly searxng_engines?: string[];
  readonly failed_engines?: string[];
}

export interface DiscoverMatches extends SearchPage {
  readonly duplicates: boolean;
}

export type EngineSetupIssue = "searxng_engines_required" | "searxng_engines_missing";
export type SearchIssue =
  | EngineSetupIssue
  | "searxng_engines_changed"
  | "scope_too_long"
  | "search_provider_setup_required"
  | "search_unavailable"
  | "signed_out";
type SearchReply = { kind: "results"; page: SearchPage } | { kind: SearchIssue };

interface SearchWrite {
  readonly id: number;
  readonly scope: SearchScope;
  readonly revision: string | undefined;
}

export const searchDiscover: Mutation<SearchWrite, SearchReply> = {
  owner: projectsOwner,
  // Search spends credits but doesn't change a saved record. A fresh explicit
  // search must not wait behind an earlier request for more results.
  record: ({ id }) => ["discover", "search", id],
  async write({ scope, revision }, { request }) {
    const builtin = scope.provider === "searxng";
    const input = builtin ? { ...scope, searxng_revision: revision } : scope;
    const response = await request("discover/search", json("POST", input));
    if (!response.ok) return { kind: await searchIssue(response, builtin) };
    const body: unknown = await response.json();
    const page = decodePage(body, builtin);
    if (!page) return { kind: "search_unavailable" };
    return { kind: "results", page };
  },
};

function record(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function strings(value: unknown) {
  return Array.isArray(value) ? value.filter((text): text is string => typeof text === "string") : [];
}

function pageNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0;
}

function decodePage(value: unknown, builtin: boolean): SearchPage | undefined {
  if (!record(value)) return;
  const { results, next_page, partial, searxng_revision, searxng_engines, failed_engines } = value;
  if (!Array.isArray(results) || typeof partial !== "boolean" || (next_page !== null && !pageNumber(next_page))) return;
  const listings = results.flatMap((item: unknown) => decodeListing(item) ?? []);
  return {
    results: listings,
    next_page,
    partial,
    ...(builtin && typeof searxng_revision === "string" ? { searxng_revision } : {}),
    ...(builtin ? { searxng_engines: strings(searxng_engines), failed_engines: strings(failed_engines) } : {}),
  };
}

function decodeListing(item: unknown): SearchResult | undefined {
  if (!record(item)) return;
  const { url, title, domain, snippet, listing_profile_id, engine_count, details, thumbnail_url, images } = item;
  if (typeof url !== "string" || !webUrl(url) || typeof title !== "string" || typeof domain !== "string") return;
  const previews = trustedPreviews(thumbnail_url, images);
  const [thumbnail] = previews;
  return {
    title,
    url,
    domain,
    snippet: typeof snippet === "string" ? snippet : null,
    ...(typeof listing_profile_id === "string" ? { listing_profile_id } : {}),
    ...(pageNumber(engine_count) ? { engine_count } : {}),
    ...(typeof details === "string" ? { details } : {}),
    ...(thumbnail ? { thumbnail_url: thumbnail, images: previews } : {}),
  };
}

function trustedPreviews(thumbnail: unknown, images: unknown) {
  const urls = [typeof thumbnail === "string" ? thumbnail : undefined, ...strings(images)].map(discoveryPreview);
  return [...new Set(urls.filter((url) => url !== undefined))];
}

async function searchIssue(response: Response, builtin: boolean): Promise<SearchIssue> {
  const { status } = response;
  if (status === 401) return "signed_out";
  if (status !== 409 && status !== 422) return "search_unavailable";
  const body: unknown = await response.json().catch(() => null);
  const code = record(body) ? body["code"] : undefined;
  if (status === 422 && code === "scope_too_long") return code;
  if (!builtin && code === "search_provider_setup_required") return code;
  if (builtin && status === 409 && isEngineIssue(code)) return code;
  return "search_unavailable";
}

export function isEngineIssue(code: unknown): code is EngineSetupIssue | "searxng_engines_changed" {
  return (
    code === "searxng_engines_required" || code === "searxng_engines_missing" || code === "searxng_engines_changed"
  );
}

export function mergePage(page: SearchPage, current: number, previous?: DiscoverMatches): DiscoverMatches {
  const earlier = previous?.results ?? [];
  // The full URL preserves MakerWorld profiles. Keep the first result so an
  // open preview or import never changes when a later engine repeats it.
  const unique = new Map(earlier.map((item) => [item.url, item]));
  for (const item of page.results) if (!unique.has(item.url)) unique.set(item.url, item);
  const added = unique.size - earlier.length;
  const failed = [...new Set([...(previous?.failed_engines ?? []), ...(page.failed_engines ?? [])])];
  return {
    ...page,
    results: [...unique.values()],
    duplicates: previous?.duplicates === true || added < page.results.length,
    partial: previous?.partial === true || page.partial,
    // A filtered-out page is not a repeated page.
    next_page: (page.next_page ?? current) > current && (!page.results.length || added > 0) ? page.next_page : null,
    ...(previous?.searxng_engines ? { searxng_engines: previous.searxng_engines } : {}),
    failed_engines: failed,
  };
}
