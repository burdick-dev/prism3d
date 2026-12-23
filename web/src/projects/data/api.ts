import { json, request, requireSuccess } from "../../settings/projects/legacy/discover-api";
import { discoveryPreview, webUrl } from "./web-url";

export type {
  Community,
  DiscoverSettings,
  SearchProviderInfo,
  SearxngEngines,
} from "../../settings/projects/legacy/discover-api";

export type SearchScope = { provider: string; query: string; domains: string[]; page?: number };
export type SearchResult = {
  title: string;
  url: string;
  listing_profile_id?: string;
  domain: string;
  engine_count?: number;
  snippet: string | null;
  thumbnail_url?: string | undefined;
  details?: string;
  images?: string[];
};
type SearchPage = {
  results: SearchResult[];
  next_page: number | null;
  partial: boolean;
  searxng_revision?: string;
  searxng_engines?: string[] | undefined;
  failed_engines?: string[];
};
export type SearxngSearchIssue = "searxng_engines_required" | "searxng_engines_missing" | "searxng_engines_changed";
type SearchReply =
  | ({ kind: "results" } & SearchPage)
  | { kind: "scope_too_long" | "search_provider_setup_required" | SearxngSearchIssue };

/** A listing anchor identifies a link, not the contents of the selected file. */
export function listingTitle({ title, listing_profile_id }: SearchResult) {
  return listing_profile_id ? `${title} · Profile ${listing_profile_id}` : title;
}

export async function searchDiscover(scope: SearchScope, revision?: string): Promise<SearchReply> {
  const builtin = scope.provider === "searxng";
  const body = builtin ? { ...scope, searxng_revision: revision } : scope;
  const response = await request("/search", json("POST", body));
  const issue = await searchIssue(response, builtin);
  if (issue) return { kind: issue };
  requireSuccess(response);
  const page: SearchPage = await response.json();
  return {
    kind: "results",
    next_page: page.next_page,
    partial: page.partial,
    ...(builtin ? engineDetails(page) : {}),
    results: page.results.filter(({ url }) => webUrl(url)).map(withSafePreviews),
  };
}

function engineDetails({ searxng_revision, searxng_engines, failed_engines }: SearchPage) {
  return {
    ...(typeof searxng_revision === "string" ? { searxng_revision } : {}),
    ...(Array.isArray(searxng_engines) ? { searxng_engines } : {}),
    ...(Array.isArray(failed_engines) ? { failed_engines } : {}),
  };
}

async function searchIssue(response: Response, builtin: boolean) {
  const { status } = response;
  if (status !== 422 && status !== 409) return;
  const error: { code?: unknown } | null = await response.json().catch(() => null);
  return knownSearchIssue(status, builtin, error?.code);
}

function knownSearchIssue(status: number, builtin: boolean, code: unknown) {
  if (status === 422 && code === "scope_too_long") return code;
  if (!builtin && code === "search_provider_setup_required") return code;
  if (builtin && status === 409 && isSearxngSearchIssue(code)) return code;
  return undefined;
}

export function isSearxngSearchIssue(code: unknown): code is SearxngSearchIssue {
  return (
    code === "searxng_engines_required" || code === "searxng_engines_missing" || code === "searxng_engines_changed"
  );
}

function withSafePreviews(item: SearchResult): SearchResult {
  const previews = [item.thumbnail_url, ...(item.images ?? [])].map(discoveryPreview);
  const images = [...new Set(previews.filter((src) => src !== undefined))];
  return { ...item, thumbnail_url: images[0], images };
}
