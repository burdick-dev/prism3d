import type { Mutation } from "@prism3d/shared/runtime";
import { candidatesKey } from "./candidates";
import { filamentApi, filamentHeaders, record, type SlotPlace, slotInventoryKey } from "./slot-inventory";

type Assignment = { code: string; place: SlotPlace };
type Outcome = { status: "assigned" } | { status: "refused"; reason: string };
export const assignmentFailed = "The spool could not be assigned.";

export const assignSpool: Mutation<Assignment, Outcome> = {
  owner: filamentApi,
  record: ({ code }) => ["spool", code],
  async write({ code, place }, context) {
    const headers = filamentHeaders(context);
    headers.set("Content-Type", "application/json");
    try {
      const response = await context.request(`spools/${encodeURIComponent(code)}/place`, {
        method: "PUT",
        headers,
        body: JSON.stringify({ place: place.code, ...(place.position === null ? {} : { position: place.position }) }),
      });
      if (response.ok) return { status: "assigned" };
      const reason = record(await response.json())?.["error"];
      if (typeof reason === "string") return { status: "refused", reason };
    } catch {
      // A failed transport or an unreadable refusal has no message to display.
    }
    return { status: "refused", reason: assignmentFailed };
  },
  effects(outcome, { code }, cache) {
    if (outcome.status === "assigned") cache.invalidate(slotInventoryKey, candidatesKey, ["spool", code]);
  },
};
