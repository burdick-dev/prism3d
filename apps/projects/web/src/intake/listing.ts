import type { ListingResult as SearchListing } from "../screen/navigation";
import { discoveryPreview } from "../screen/web-url";

export type ListingResult = Pick<SearchListing, "title" | "url" | "listing_profile_id" | "snippet" | "thumbnail_url">;

export function listingTitle({ title, listing_profile_id }: ListingResult) {
  return listing_profile_id ? `${title} · Profile ${listing_profile_id}` : title;
}

/** Presentation only; a result never supplies a creator or license claim. */
export function listingPresentation(result: ListingResult) {
  return { title: result.title, snippet: result.snippet, thumbnail_url: discoveryPreview(result.thumbnail_url) };
}
