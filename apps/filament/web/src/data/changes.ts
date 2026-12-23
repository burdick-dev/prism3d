import type { DataOwner, ResourceKey } from "@prism3d/shared/runtime";
import { keys } from "./keys";

type Kind = "spools" | "places" | "drying" | "reusable";

const each = (ids: readonly string[] | null, key: (id: string) => ResourceKey, any: ResourceKey) =>
  ids ? ids.map(key) : [any];

const printerStock = [keys.unlinkedSlots, keys.untaggedSpools, ["printer slot"]];

export function affected(kind: Kind, ids: readonly string[] | null): readonly ResourceKey[] {
  switch (kind) {
    case "spools":
      return [
        ...each(ids, keys.spool, ["spool"]),
        keys.shelf,
        keys.usedUp,
        keys.onOrder,
        keys.places,
        ["place"],
        keys.suggestions,
        keys.catalog,
        ...printerStock,
      ];
    case "places":
      return [...each(ids, keys.place, ["place"]), keys.places, keys.shelf, ["spool"], ["dryer"], ...printerStock];
    case "drying":
      return [...each(ids, keys.spool, ["spool"]), keys.shelf, keys.places, ["place"], ["dryer"]];
    case "reusable":
      return [keys.reusableSpools];
  }
}

function noticeIds(event: MessageEvent): readonly string[] | null | undefined {
  try {
    const notice: unknown = JSON.parse(String(event.data));
    if (notice === null || typeof notice !== "object" || Array.isArray(notice)) return undefined;
    if (!("ids" in notice)) return null;
    const { ids } = notice;
    if (Array.isArray(ids) && ids.every((id): id is string => typeof id === "string")) return ids;
  } catch {
    // A malformed message is not a change notice.
  }
  return undefined;
}

function changes(kind: Kind) {
  return (event: MessageEvent) => {
    const ids = noticeIds(event);
    return ids === undefined ? [] : affected(kind, ids);
  };
}

export const filament = {
  id: "filament",
  changes: {
    path: "events",
    events: {
      spools: changes("spools"),
      places: changes("places"),
      drying: changes("drying"),
      reusable: changes("reusable"),
    },
  },
} satisfies DataOwner;
