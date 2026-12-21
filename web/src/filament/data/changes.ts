import type { QueryKey } from "@tanstack/react-query";
import { appHref } from "../../app-path";
import { STREAM } from "../../filament-events";
import { keys, queryClient, refresh, streamIs } from "./query";

/**
 * The change stream (ADR 0020): the filament service says what changed, never its content, and
 * the answers it may have changed are marked old, so a page showing one reads it again. While the
 * stream is open an answer stays fresh for five minutes; while it is down none is fresh, and every
 * page reads again when it opens.
 */
export { STREAM };

export type Kind = "spools" | "places" | "drying" | "reusable";

const KINDS: Kind[] = ["spools", "places", "drying", "reusable"];

/** A key for each id, or the kind's prefix when the event names none, which means any. */
const each = (ids: string[] | null, key: (id: string) => QueryKey, any: QueryKey) => (ids ? ids.map(key) : [any]);

/**
 * The answers a change of `kind` may have changed. A spool shows on My spools, Used up, On order, its place,
 * its filament's owned count in the catalog and the suggestions to link. A place shows on its
 * spools too. A drying run shows on its spools and its dryer.
 */
export function affected(kind: Kind, ids: string[] | null): QueryKey[] {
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
      ];
    case "places":
      return [...each(ids, keys.place, ["place"]), keys.places, keys.shelf, ["spool"]];
    case "drying":
      return [...each(ids, keys.spool, ["spool"]), keys.shelf, keys.places, ["place"]];
    case "reusable":
      return [keys.reusableSpools];
  }
}

/** The ids an event names, or null for any of its kind. */
function idsOf(event: Event): string[] | null {
  const data = event instanceof MessageEvent ? JSON.parse(String(event.data)) : {};
  return Array.isArray(data.ids) ? data.ids : null;
}

/** Marks every answer old, stopping and restarting any read on its way. */
async function refreshAll() {
  await queryClient.cancelQueries();
  await queryClient.invalidateQueries();
}

/**
 * Opens the change stream and keeps the answers it covers up to date until the returned function
 * closes it. Each time it opens, the first time included, every answer is marked old: a change may
 * have been committed while nothing was listening. When it drops, every answer is marked old, and
 * none is fresh until it is back. The browser opens it again by itself.
 */
export function startChanges(): () => void {
  if (typeof EventSource === "undefined") return () => {};
  const source = new EventSource(appHref(STREAM));
  source.addEventListener("open", () => {
    streamIs(true);
    void refreshAll();
  });
  source.addEventListener("error", () => {
    streamIs(false);
    void queryClient.invalidateQueries({ refetchType: "none" });
  });
  source.addEventListener("reset", () => void refreshAll());
  for (const kind of KINDS) {
    source.addEventListener(kind, (event) => {
      for (const key of affected(kind, idsOf(event))) void refresh(key);
    });
  }
  return () => {
    source.close();
    streamIs(false);
  };
}
