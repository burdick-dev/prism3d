/** A private Filament response carries this opaque proof; callers keep it with the reviewed draft. */
export type PlacementReview = string;

export const placementHeader = "X-Filament-Placement-Review";
export const stalePlacement = "stale_placement_review";
export const unreadReview = {
  ok: false,
  refused: true,
  code: stalePlacement,
  error: "The placement could not be reviewed. Close and open the editor again.",
} as const;

export function placementReviewOf(value: unknown): PlacementReview | null {
  return typeof value === "string" && /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(value) ? value : null;
}

/** A neighbouring slot's proof (including null for a holder) can never stand in for this one. */
export function placementReviewAt(value: unknown, position: number | null): PlacementReview | null {
  if (!Array.isArray(value)) return null;
  const entries: readonly unknown[] = value;
  const matching = entries.filter((entry) => slotReview(entry) && entry.position === position);
  const [review] = matching;
  return matching.length === 1 && slotReview(review) ? placementReviewOf(review.token) : null;
}

function slotReview(value: unknown): value is { position: unknown; token?: unknown } {
  return value !== null && typeof value === "object" && "position" in value;
}

export function placementRefusal(status: number, body: unknown) {
  return status === 409 && body !== null && typeof body === "object" && "code" in body && body.code === stalePlacement;
}

export function refusalMessage(body: unknown): string | undefined {
  return body !== null && typeof body === "object" && "error" in body && typeof body.error === "string"
    ? body.error
    : undefined;
}
