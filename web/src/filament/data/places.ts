// Places as the filament service answers them (/api/filament/places, #123 step 5.4), and how the
// Places page reads them. Nothing here renders.

import type { PlacementReview } from "../../placement-review";
import { read } from "./catalog";
import { shortDay } from "./drying";
import { counted, grams } from "./format";
import type { PrinterReading } from "./printer-places";
import type { RfidTag } from "./rfid-tags";
import { send } from "./spool-changes";
import type { FilamentName, Group, Shelf, Spool, SpoolColor } from "./spools";
import { colorKey, groupKey, HOLDING } from "./spools";
import { CROWDED, kindParts } from "./spots";

/** A spool as a place card shows it. */
export type Chip = {
  id: string;
  code: string;
  color: SpoolColor | null;
  filament: FilamentName | null;
  remaining_grams: number;
  starting_grams: number;
  running_low: boolean;
  /** Its column and row on a shelf or cabinet, or null when it has no spot yet. */
  column: number | null;
  row: number | null;
  /** Its position in an AMS, or null outside one or with no position yet. */
  position: number | null;
  has_rfid?: boolean;
  /** Where Return puts it, as a person reads it ("Cube shelf, column 3, row 1"), when it has a home. */
  home: string | null;
  /** For a spool in no place, where its last move took it out of ("H2D A, position 3") and when. */
  taken_out: { from: string; at: string } | null;
};

/** The places you add; AMS units and external holders come from what printers report. */
export type StoredKind = "shelf" | "cabinet" | "dryer";

/** The printer an AMS or external holder is on, or for an AMS not attached, the one it was last on. */
export type PlacePrinter = { id: string; name: string; model: string | null; offline: boolean; job_state?: string };

/** A mismatch or an unclaimed tag, verified again by the service when linked. */
export type Reported = { position: number | null; filament: string; rfid_tag?: RfidTag };

/** What a printer's report cannot settle about a spot, as a code the app words. */
export type PositionNote = { position: number | null; note: string };

export type PlaceCard = {
  /** Its three-character code, which names it in every request and answer, its page address and label: "R7K". */
  code: string;
  name: string;
  kind: StoredKind | "ams" | "external";
  /** For a shelf or cabinet, how many columns stand side by side and how many rows each has. */
  columns: number | null;
  rows: number | null;
  /** Whether the cabinet has a dehumidifier, independent of live readings. */
  dehumidifier: boolean;
  position: number;
  /** For an AMS or external holder, its printer; null once the workshop no longer has it. */
  printer: PlacePrinter | null;
  /** For an external holder, its name on the printer: "External left". */
  label: string | null;
  /** For an AMS, its model ("AMS 2 Pro") and how many positions it has. */
  unit_model: string | null;
  positions: number | null;
  /** Whether this AMS or external holder belongs to a current printer connection. */
  attached: boolean;
  /** For a dryer, when its latest drying run started. */
  last_dried: string | null;
  /** Independent of inventory and of any discrepancy the printer reports. */
  readings?: PrinterReading[];
  /** For an AMS or external holder, the spots whose report differs from the spool placed there. */
  reported: Reported[];
  /** For an AMS or external holder, what its printer's report cannot settle about a spot. */
  notes: PositionNote[];
  placement_reviews?: unknown;
  spools: Chip[];
};

export type Places = { places: PlaceCard[]; not_placed: Chip[] };

export type OnePlace = {
  place: {
    code: string;
    name: string;
    kind: PlaceCard["kind"];
    path: string;
    columns: number | null;
    rows: number | null;
    dehumidifier: boolean;
    last_dried: string | null;
  };
  shelf: Shelf;
};

/**
 * What Add a place and Edit place send. Only a shelf or cabinet has columns and rows; an AMS
 * sends only its name.
 */
export type PlaceForm = {
  name: string;
  kind?: StoredKind | undefined;
  columns?: number;
  rows?: number;
  /** Only a cabinet has one. */
  dehumidifier?: boolean | undefined;
};

export const getPlaces = () => read<Places>("/api/filament/places");

export const getPlace = (code: string) => read<OnePlace>(`/api/filament/places/${encodeURIComponent(code)}`);

export const addPlace = (form: PlaceForm) => send<{ code: string }>("POST", "/api/filament/places", form);

export const editPlace = (code: string, form: PlaceForm) =>
  send<{ code: string }>("PATCH", `/api/filament/places/${encodeURIComponent(code)}`, form);

export const deletePlace = (code: string) => send<null>("DELETE", `/api/filament/places/${encodeURIComponent(code)}`);

export const orderPlaces = (codes: string[]) => send<null>("PUT", "/api/filament/places/order", { codes });

/** A spot a move asks for; `column` is left out in a place with one column. An AMS has positions instead. */
export type SpotChoice = { column?: number | undefined; row?: number | undefined; position?: number };
export type Expected = { place: string; occupants: string[]; seen_at?: string; from_place?: string };

/** Moves the spool to the place with code `place`; null takes it out of every place, and no spot leaves it at none. */
export const moveSpool = (
  code: string,
  place: string | null,
  spot: SpotChoice | null = null,
  expected?: Expected,
  review?: PlacementReview | null,
) => send<Spool>("PUT", `/api/filament/spools/${code}/place`, { place, ...spot, expected }, review);

export const returnSpool = (code: string) => send<Spool>("POST", `/api/filament/spools/${code}/return`);

/**
 * "Shelf · 3 columns × 2 rows · 8 spools", "Cabinet · 2 rows · has a dehumidifier · 3 spools",
 * "Dryer · 2 spools · last dried Dec 8".
 */
export function placeSummary(place: PlaceCard): string {
  const spools = place.spools;
  const parts = [...kindParts(place), counted(spools.length, "spool", "spools")];
  const low = spools.filter((spool) => spool.running_low).length;
  if (spools.length > CROWDED && low > 0) parts.push(`${low} running low`);
  if (place.last_dried) parts.push(`last dried ${shortDay(place.last_dried)}`);
  return parts.join(" · ");
}

/** "Azure Blue" and "Panchroma Basic PLA · 1000 g", as a chip reads; the chip adds the code after the color. */
export function chipText(chip: Chip): { title: string; detail: string } {
  const filament = chip.filament ? `${chip.filament.brand} ${chip.filament.name}` : "Not in the catalog";
  const detail = [filament, grams(chip.remaining_grams), ...(chip.running_low ? ["running low"] : [])];
  return { title: chip.color?.name ?? "Unknown color", detail: detail.join(" · ") };
}

/** "today", "yesterday" or "on Dec 8", in the person's own time zone. */
export function relativeDay(iso: string, now = new Date()): string {
  const midnight = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
  const days = Math.round((midnight(now) - midnight(new Date(iso))) / 86_400_000);
  if (days === 0) return "today";
  if (days === 1) return "yesterday";
  return `on ${shortDay(iso)}`;
}

/** A Holding chip's line: "Bambu Lab PLA Matte · 610 g · taken out of H2D A, position 3 today". */
export function notPlacedDetail(chip: Chip, now = new Date()): string {
  const detail = chipText(chip).detail;
  if (!chip.taken_out) return detail;
  return `${detail} · taken out of ${chip.taken_out.from} ${relativeDay(chip.taken_out.at, now)}`;
}

/** The most colors a material row draws before "+N". */
export const SWATCHES = 8;

/** `material` is null for the spools with no filament, which the row calls Other. */
export type MaterialRow = { material: string | null; count: number; colors: SpoolColor[]; more: number };

/** A crowded place's spools by material, most first, each with its colors; Other last among equals. */
export function byMaterial(spools: Chip[]): MaterialRow[] {
  const rows = new Map<string | null, { count: number; colors: Map<string, SpoolColor> }>();
  for (const spool of spools) {
    const material = spool.filament?.material ?? null;
    const row = rows.get(material) ?? { count: 0, colors: new Map() };
    row.count += 1;
    if (spool.color) row.colors.set(colorKey(spool.color), spool.color);
    rows.set(material, row);
  }
  return [...rows]
    .map(([material, row]) => {
      const colors = [...row.colors.values()];
      return {
        material,
        count: row.count,
        colors: colors.slice(0, SWATCHES),
        more: Math.max(0, colors.length - SWATCHES),
      };
    })
    .sort((a, b) => b.count - a.count || (a.material ?? "\uffff").localeCompare(b.material ?? "\uffff"));
}

/** Where the spool is and where Return takes it, as the Where it is card reads it. */
export function whereLines(spool: Spool, withPrinters: boolean) {
  if (spool.archived_at) {
    return { line: `Nowhere: ${spool.archive_reason ? "archived" : "used up"}`, explain: null, home: null };
  }
  const place = spool.place;
  if (!place) {
    const home = spool.home?.path ?? null;
    const destinations = withPrinters ? "a shelf, a cabinet, a dryer or a printer" : "a shelf, a cabinet or a dryer";
    return {
      line: HOLDING,
      explain: home ? `Its home is ${home}.` : `Move it to ${destinations}.`,
      home,
    };
  }
  const there = spool.home?.code === place.code && spool.home.column === place.column && spool.home.row === place.row;
  const home = spool.home && !there ? spool.home.path : null;
  return { line: place.path, explain: home ? `Back to ${home} when it comes out.` : null, home };
}

/** "61.4 kg", as One place counts what is left. */
export const kilograms = (grams: number) => `${(Math.round(grams / 100) / 10).toFixed(1)} kg`;

export type FilamentRow = {
  key: string;
  name: string;
  /** "PLA · 23 spools · 14.6 kg". */
  detail: string;
  colors: SpoolColor[];
  low: number;
  spools: number;
};

/** One row per filament on One place (Figma 149:2422), with its colors and what is left. */
export function filamentRows(groups: Group[]): FilamentRow[] {
  return groups.map((group) => {
    const colors = new Map<string, SpoolColor>();
    for (const spool of group.spools) if (spool.color) colors.set(colorKey(spool.color), spool.color);
    const left = group.spools.reduce((sum, spool) => sum + spool.remaining_grams, 0);
    const filament = group.filament;
    const name = filament ? `${filament.brand} ${filament.name}` : "Not in the catalog";
    return {
      key: groupKey(group),
      name,
      detail: [filament?.material, counted(group.spools.length, "spool", "spools"), kilograms(left)]
        .filter(Boolean)
        .join(" · "),
      colors: [...colors.values()],
      low: group.spools.filter((spool) => spool.running_low).length,
      spools: group.spools.length,
    };
  });
}
