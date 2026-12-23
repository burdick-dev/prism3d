// Your spools as the filament service answers them (/api/filament/spools), and how My spools
// filters them. Nothing here renders.

import type { RequestContext } from "@prism3d/shared/runtime";
import type { PlaceKind } from "../../../../../shared/web/src/filament-place";
import { type Drying, type Measurement, read } from "./catalog";
import type { DryingRun } from "./drying";
import { SpoolReadError } from "./errors";
import type { SpoolPrint } from "./prints";
import { request } from "./request";

export type { PlaceKind } from "../../../../../shared/web/src/filament-place";

/** The display name for an in-stock spool with no physical place, never a place code. */
export const HOLDING = "Holding";

/**
 * Where a spool is. `path` reads the place and its spot: "Cube shelf, column 3, row 1", "Bookshelf,
 * row 2" when the place has one column, or "H2D A, position 3". `column` and `row` are null with no
 * spot, and `position` outside an AMS or with no position yet.
 */
export type SpoolPlace = {
  code: string;
  name: string;
  kind: PlaceKind;
  path: string;
  column: number | null;
  row: number | null;
  position: number | null;
};

export type SpoolColor = {
  id: string;
  name: string;
  hex: string | null;
  hexes: string[];
  transmission_distance: number | null;
};

/** `drying` is how the catalog says to dry it, for Record drying's suggestion. */
export type FilamentName = {
  id: string;
  brand: string;
  name: string;
  material: string;
  diameters: number[];
  drying: Drying;
};

/** `color` is null once the color has left the catalog. */
export type ListedSpool = {
  id: string;
  code: string;
  color: SpoolColor | null;
  place: SpoolPlace | null;
  remaining_grams: number;
  starting_grams: number;
  running_low: boolean;
  /** Where and in which order it was purchased, which the search also looks in. */
  seller: string | null;
  order_number: string | null;
  /** For a spool whose filament is still to be chosen, what the seller called it. */
  to_choose?: string | null;
};

/**
 * One filament's spools; `filament` is null for spools whose filament is still to be chosen,
 * `to_choose`, and for spools no longer in the catalog.
 */
export type Group = { filament: FilamentName | null; to_choose?: boolean; spools: ListedSpool[] };

/**
 * A group's key: its catalog filament's id, or for custom spools, which have none, the brand and
 * name they share; "to choose" and "unknown" for spools without values.
 */
export function groupKey(group: Group): string {
  if (group.filament) return group.filament.id || `custom ${group.filament.brand} ${group.filament.name}`;
  return group.to_choose ? "to choose" : "unknown";
}

/** A spool color's key: its catalog id, or a custom spool's name and hex. */
export const colorKey = (color: SpoolColor) => color.id || `custom ${color.name} ${color.hex ?? ""}`;

export type Counts = {
  spools: number;
  in_printers: number;
  drying: number;
  running_low: number;
  /** Used up and archived spools, which the other counts leave out. */
  used_up: number;
  /** Spools bought but not yet received, which the other counts leave out too. */
  on_order: number;
};

export type Shelf = { attribution: string | null; counts: Counts; groups: Group[] };

export type BoughtAs = "spool" | "cardboard" | "refill";

/** What the filament sits on now. A refill has none until it is put on a reusable spool. */
export type Holder =
  | { kind: "own"; empty_grams: number }
  | { kind: "reusable"; id: string; name: string; empty_grams: number };

export type EventKind =
  | "added"
  | "edited"
  | "weighed"
  | "holder"
  | "used_up"
  | "archived"
  | "restored"
  | "moved"
  | "tag_added"
  | "tag_removed"
  | "details_updated"
  | "linked"
  | "removed"
  | "unremoved"
  | "took_over"
  | "received";

/** An NFC tag typed by hand or an RFID tag a printer read. A released one is free for another spool. */
export type SpoolTag = {
  id: string;
  kind: "nfc" | "bambu_rfid";
  value: string;
  added_at: string;
  released_at: string | null;
};

/** One change in a spool's history; `detail` depends on the kind. */
export type SpoolEvent = { kind: EventKind; detail: Record<string, unknown>; at: string };

export type Spool = ListedSpool & {
  /** Linked to no catalog color: a custom spool, whose values are its own. A spool to be chosen is not one. */
  custom: boolean;
  filament: (FilamentName & { density: number | null }) | null;
  /** Its filament's data sheet results, from the spool's own copy of the catalog. */
  datasheet: Measurement[];
  /** Purchase fields are redacted for monitoring-only requests. */
  bought_as: BoughtAs | null;
  holder: Holder | null;
  bought_on: string | null;
  seller: string | null;
  order_number: string | null;
  /** Exact, as the service keeps it: "24.99". */
  price: string | null;
  currency: string | null;
  lot: string | null;
  notes: string | null;
  added_at: string;
  archived_at: string | null;
  archive_reason: string | null;
  /** When a used-up spool was removed from every list and picker; null while it is not. */
  removed_at: string | null;
  /** Bought but not yet received: no place, and no move, weighing, use or drying until it is. */
  on_order: boolean;
  /** The storage Return takes it back to; kept while it is in an AMS, on a holder or in a dryer. */
  home: { code: string; path: string; column: number | null; row: number | null } | null;
  /** Oldest first. The QR label is not listed: every spool has one. */
  tags: SpoolTag[];
  /** The drying runs it was in, newest first. */
  drying: DryingRun[];
  /** The prints it fed, newest first: the latest few. */
  prints: SpoolPrint[];
  /** Oldest first. */
  history: SpoolEvent[];
};

export const getShelf = (context: RequestContext) => read<Shelf>("/api/filament/spools", context);

/** `null` when no spool has that code. */
export async function getSpool(code: string, context: RequestContext): Promise<Spool | null> {
  const path = `/api/filament/spools/${encodeURIComponent(code)}`;
  const headers = new Headers({ Accept: "application/json" });
  const { access } = context.session;
  if (access.role !== "guest") headers.set("X-Filament-If-Profile", access.profile);
  const response = await request(path, { headers }, context);
  if (response.status === 404) return null;
  if (!response.ok) throw new SpoolReadError(response.status);
  const data = (await response.json()) as Spool;
  if (data?.code !== code) throw new TypeError("Filament replied with a different spool");
  return data;
}
