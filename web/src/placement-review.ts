/** An opaque, session-bound proof for a single machine placement preview. */
export type PlacementReview = string;

export const unreadPlacementReview = "The placement could not be reviewed. Close and open the editor again.";

export function placementReviewOf(value: unknown): PlacementReview | null {
  return typeof value === "string" && /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(value) ? value : null;
}

export function placementReviewHeaders(review: PlacementReview | null | undefined): Record<string, string> {
  return review ? { "X-Filament-Placement-Review": review } : {};
}
