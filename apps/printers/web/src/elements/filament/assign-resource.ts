import type { Mutation } from "@prism3d/shared/runtime";
import { candidatesKey } from "./candidates";
import { filamentApi, filamentHeaders, record, type SlotPlace, slotInventoryKey } from "./slot-inventory";

type Assignment = { code: string; place: SlotPlace };
type Outcome = { status: "assigned" } | { status: "refused" | "stale"; reason: string };
export const assignmentFailed = "The spool could not be assigned.";
const reviewAgain = "The placement could not be reviewed. Close and open the editor again.";

export const assignSpool: Mutation<Assignment, Outcome> = {
  owner: filamentApi,
  record: ({ code }) => ["spool", code],
  async write({ code, place }, context) {
    // This route also accepts unconditional stock moves. A slot assignment must never become one.
    if (!place.placementReview) return { status: "stale", reason: reviewAgain };
    const headers = filamentHeaders(context);
    headers.set("Content-Type", "application/json");
    headers.set("X-Filament-Placement-Review", place.placementReview);
    try {
      const response = await context.request(`spools/${encodeURIComponent(code)}/place`, {
        method: "PUT",
        headers,
        body: JSON.stringify({ place: place.code, ...(place.position === null ? {} : { position: place.position }) }),
      });
      if (response.ok) return { status: "assigned" };
      return refused(record(await response.json()));
    } catch {
      // A failed transport or an unreadable refusal has no message to display.
    }
    return { status: "refused", reason: assignmentFailed };
  },
  effects(outcome, { code }, cache) {
    if (outcome.status === "assigned") cache.invalidate(slotInventoryKey, candidatesKey, ["spool", code]);
    if (outcome.status === "stale") cache.invalidate(slotInventoryKey);
  },
};

function refused(body: Record<string, unknown> | null): Outcome {
  const reason = body?.["error"];
  if (body?.["code"] === "stale_placement_review") {
    return { status: "stale", reason: typeof reason === "string" ? reason : reviewAgain };
  }
  return { status: "refused", reason: typeof reason === "string" ? reason : assignmentFailed };
}
