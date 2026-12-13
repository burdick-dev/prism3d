// Your spools as the filament service answers them (/api/filament/spools), and how My spools
// filters them. Nothing here renders.

import { loginPath } from "../../sign-in/flow";
import { answer, type Drying, type Measurement, read, SignedOut } from "./catalog";
import type { DryingRun } from "./drying";
import type { SpoolPrint } from "./prints";
import type { RfidTag } from "./rfid-tags";

export type PlaceKind = "shelf" | "cabinet" | "dryer" | "ams" | "external" | "used";

/**
 * Where a spool is. `path` reads the place and its spot: "Cube shelf, column 3, row 1", "Bookshelf,
 * row 2" when the place has one column, or "H2D A, position 3". `column` and `row` are null with no
 * spot, and `position` outside an AMS or with no position yet.
 */
export type SpoolPlace = {
  id: string;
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
  number: number;
  color: SpoolColor | null;
  place: SpoolPlace | null;
  remaining_grams: number;
  starting_grams: number;
  running_low: boolean;
};

/** One filament's spools; `filament` is null for spools no longer in the catalog. */
export type Group = { filament: FilamentName | null; spools: ListedSpool[] };

export type Counts = {
  spools: number;
  in_printers: number;
  drying: number;
  running_low: number;
  /** Used up and archived spools, which the other counts leave out. */
  used_up: number;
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
  | "tag_removed";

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
  filament: (FilamentName & { density: number | null }) | null;
  /** Its filament's data sheet results, from the spool's own copy of the catalog. */
  datasheet: Measurement[];
  bought_as: BoughtAs;
  holder: Holder | null;
  bought_on: string | null;
  seller: string | null;
  /** Exact, as the service keeps it: "24.99". */
  price: string | null;
  currency: string | null;
  lot: string | null;
  notes: string | null;
  added_at: string;
  archived_at: string | null;
  archive_reason: string | null;
  /** The storage Return takes it back to; kept while it is in an AMS, on a holder or in a dryer. */
  home: { id: string; path: string; column: number | null; row: number | null } | null;
  /** Oldest first. The QR label is not listed: every spool has one. */
  tags: SpoolTag[];
  /** The drying runs it was in, newest first. */
  drying: DryingRun[];
  /** The prints it fed, newest first: the latest few. */
  prints: SpoolPrint[];
  /** Oldest first. */
  history: SpoolEvent[];
};

/** What the Add a spool form sends. Empty fields are left out. */
export type NewSpools = {
  color_id: string;
  count: number;
  starting_weight_grams: number;
  bought_as: BoughtAs;
  empty_spool_weight_grams?: number;
  price?: number;
  currency?: string;
  seller?: string;
  bought_on?: string;
  lot?: string;
  nfc_tag?: string;
  /** Grams left now, when the spool is not new. */
  remaining_weight_grams?: number;
  rfid_tag?: RfidTag;
  place_id?: string;
  /** Its position in that place, when the place is an AMS. */
  position?: number;
  size?: { weight: number; diameter: number; refill: boolean };
};

export const getShelf = () => read<Shelf>("/api/filament/spools");

export const nextNumber = async () => (await read<{ number: number }>("/api/filament/spools/next-number")).number;

/** `null` when no spool has that number. */
export async function getSpool(number: number): Promise<Spool | null> {
  const path = `/api/filament/spools/${number}`;
  const response = await answer(path);
  if (response.status === 404) return null;
  if (!response.ok) throw new Error(`${path} answered ${response.status}`);
  return (await response.json()) as Spool;
}

export type Added = { ok: true; numbers: number[] } | { ok: false; error: string };

const unsaved = "The spool could not be saved. Try again.";

/** Adds the spools. A refusal comes back with the service's words, ready to show. */
export async function addSpools(form: NewSpools): Promise<Added> {
  let response: Response;
  try {
    response = await fetch("/api/filament/spools", {
      method: "POST",
      credentials: "same-origin",
      headers: { Accept: "application/json", "Content-Type": "application/json" },
      body: JSON.stringify(form),
    });
  } catch {
    return { ok: false, error: unsaved };
  }
  if (response.status === 401) {
    window.location.assign(loginPath(window.location.pathname + window.location.search));
    throw new SignedOut("/api/filament/spools");
  }
  const body = (await response.json().catch(() => null)) as {
    spools?: { number: number }[];
    error?: string;
  } | null;
  if (response.ok) return { ok: true, numbers: (body?.spools ?? []).map((spool) => spool.number) };
  const refused = response.status === 409 || response.status === 422;
  return { ok: false, error: refused && body?.error ? body.error : unsaved };
}

/** My spools' search and filters, as they are kept in the page's address. */
export type SpoolFilters = { q: string; material: string | null; low: boolean; used: boolean };

export function spoolFiltersFrom(search: string): SpoolFilters {
  const params = new URLSearchParams(search);
  return {
    q: params.get("q") ?? "",
    material: params.get("material"),
    low: params.get("low") === "true",
    used: params.get("used") === "true",
  };
}

export function spoolSearchOf(filters: SpoolFilters): string {
  const params = new URLSearchParams();
  if (filters.q.trim()) params.set("q", filters.q);
  if (filters.material) params.set("material", filters.material);
  if (filters.low) params.set("low", "true");
  if (filters.used) params.set("used", "true");
  const text = params.toString();
  return text ? `?${text}` : "";
}

/** The materials of the spools you have, in the order first seen. */
export function materialsOf(groups: Group[]): string[] {
  const seen = new Set<string>();
  for (const group of groups) if (group.filament) seen.add(group.filament.material);
  return [...seen];
}

/**
 * Each group cut to the spools that match, without groups left empty. The search matches a
 * spool's color, its filament's brand and name, its place, or its number, with or without "#".
 */
export function filtered(groups: Group[], filters: SpoolFilters): Group[] {
  const words = filters.q.toLowerCase().split(/\s+/).filter(Boolean);
  return groups
    .filter((group) => !filters.material || group.filament?.material === filters.material)
    .map((group) => ({
      ...group,
      spools: group.spools.filter((spool) => {
        if (filters.low && !spool.running_low) return false;
        const text = [
          group.filament?.brand,
          group.filament?.name,
          spool.color?.name,
          spool.place?.path,
          `#${spool.number}`,
        ]
          .filter(Boolean)
          .join(" ")
          .toLowerCase();
        return words.every((word) => text.includes(word));
      }),
    }))
    .filter((group) => group.spools.length > 0);
}
