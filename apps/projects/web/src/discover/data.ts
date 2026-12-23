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
export type SearchReply = { kind: "results"; page: SearchPage } | { kind: SearchIssue };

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

function isPageFields(value: Record<string, unknown>): value is Record<string, unknown> & {
  results: unknown[];
  next_page: number | null;
  partial: boolean;
} {
  return (
    Array.isArray(value["results"]) &&
    typeof value["partial"] === "boolean" &&
    (value["next_page"] === null || pageNumber(value["next_page"]))
  );
}

function decodePage(value: unknown, builtin: boolean): SearchPage | undefined {
  if (!record(value) || !isPageFields(value)) return;
  const { results, next_page, partial } = value;
  return {
    results: results.flatMap((item) => decodeListing(item) ?? []),
    next_page,
    partial,
    ...(builtin ? engineFields(value) : {}),
  };
}

function engineFields(value: Record<string, unknown>) {
  const { searxng_revision, searxng_engines, failed_engines } = value;
  return {
    ...(typeof searxng_revision === "string" ? { searxng_revision } : {}),
    searxng_engines: strings(searxng_engines),
    failed_engines: strings(failed_engines),
  };
}

function listingIdentity(item: Record<string, unknown>) {
  const { url, title, domain } = item;
  if (typeof url === "string" && typeof title === "string" && typeof domain === "string" && webUrl(url)) {
    return { url, title, domain };
  }
  return undefined;
}

function listingText(item: Record<string, unknown>) {
  const { snippet, listing_profile_id, engine_count, details } = item;
  return {
    snippet: typeof snippet === "string" ? snippet : null,
    ...(typeof listing_profile_id === "string" ? { listing_profile_id } : {}),
    ...(pageNumber(engine_count) ? { engine_count } : {}),
    ...(typeof details === "string" ? { details } : {}),
  };
}

function decodeListing(item: unknown): SearchResult | undefined {
  if (!record(item)) return;
  const identity = listingIdentity(item);
  if (!identity) return;
  const images = trustedPreviews(item["thumbnail_url"], item["images"]);
  return { ...identity, ...listingText(item), thumbnail_url: images[0], images };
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
  return issueCode(status, builtin, record(body) ? body["code"] : undefined);
}

function issueCode(status: 409 | 422, builtin: boolean, code: unknown): SearchIssue {
  if (status === 422 && code === "scope_too_long") return code;
  const issue = builtin ? builtinIssue(status, code) : hostedIssue(code);
  return issue ?? "search_unavailable";
}

function hostedIssue(code: unknown) {
  return code === "search_provider_setup_required" ? code : undefined;
}

function builtinIssue(status: number, code: unknown) {
  return status === 409 && isEngineIssue(code) ? code : undefined;
}

export function isEngineIssue(code: unknown): code is EngineSetupIssue | "searxng_engines_changed" {
  return (
    code === "searxng_engines_required" || code === "searxng_engines_missing" || code === "searxng_engines_changed"
  );
}

export function mergePage(page: SearchPage, current: number, previous?: DiscoverMatches): DiscoverMatches {
  const earlier = previous?.results ?? [];
  const results = appendListings(earlier, page.results);
  const added = results.length - earlier.length;
  return {
    ...page,
    ...mergeEngineFields(page, previous),
    results,
    duplicates: previous?.duplicates === true || added < page.results.length,
    partial: previous?.partial === true || page.partial,
    next_page: continuation(current, page.next_page, page.results.length, added),
  };
}

function appendListings(earlier: SearchResult[], incoming: SearchResult[]) {
  // The full URL preserves MakerWorld profiles. Keep the first result so an
  // open preview or import never changes when a later engine repeats it.
  const unique = new Map(earlier.map((item) => [item.url, item]));
  for (const item of incoming) if (!unique.has(item.url)) unique.set(item.url, item);
  return [...unique.values()];
}

function continuation(current: number, next: number | null, received: number, added: number) {
  // A filtered-out page is not a repeated page.
  if (received > 0 && added === 0) return null;
  return next !== null && next > current ? next : null;
}

function mergeEngineFields(page: SearchPage, previous?: DiscoverMatches) {
  const engines = previous?.searxng_engines;
  const failed = [...new Set([...(previous?.failed_engines ?? []), ...(page.failed_engines ?? [])])];
  return { ...(engines ? { searxng_engines: engines } : {}), failed_engines: failed };
}
