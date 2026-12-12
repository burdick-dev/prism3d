// Drying runs through the filament service (#123 step 5.6), and how Record drying, Edit drying and
// the Drying card read them. Nothing here renders.

import type { Drying } from "./catalog";
import { type Changed, send } from "./spool-changes";
import type { FilamentName, SpoolColor } from "./spools";

/** A run as a spool's Drying card lists it. */
export type DryingRun = {
  id: string;
  /** The dryer, or null for somewhere else. */
  place: { id: string; name: string } | null;
  started_at: string;
  temperature_celsius: number | null;
  hours: number;
  notes: string | null;
  /** When it was recorded or last corrected. */
  updated_at: string;
  /** Every spool in the run, by number. */
  spools: { number: number; color: string | null }[];
};

/** How hot, how long and when: what both dialogs send. */
export type Timing = { temperature_celsius: number; hours: number; started_at: string };

export type NewRun = Timing & { place_id: string | null; spools: number[]; notes: string | null };

export const recordDrying = (run: NewRun): Promise<Changed<{ id: string }>> =>
  send<{ id: string }>("POST", "/api/filament/drying", run);

export const editDrying = (id: string, timing: Timing): Promise<Changed<null>> =>
  send<null>("PATCH", `/api/filament/drying/${encodeURIComponent(id)}`, timing);

/** A spool Record drying can hold: its number, color and the catalog's drying for its filament. */
export type DryingSpool = {
  number: number;
  color: SpoolColor | null;
  filament: FilamentName | null;
};

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** "8 Dec", in the person's own time zone. */
export function shortDay(iso: string): string {
  const date = new Date(iso);
  return `${date.getDate()} ${MONTHS[date.getMonth()]}`;
}

const two = (value: number) => String(value).padStart(2, "0");

/** "8 Dec 20:00". */
export function dayAndTime(iso: string): string {
  const date = new Date(iso);
  return `${shortDay(iso)} ${two(date.getHours())}:${two(date.getMinutes())}`;
}

/** The value a datetime-local field shows for `iso`, in the person's own time zone. */
export function localInput(iso: string): string {
  const date = new Date(iso);
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}T${two(date.getHours())}:${two(date.getMinutes())}`;
}

/** "6 h", "4.5 h". */
export const hoursText = (hours: number) => `${Math.round(hours * 10) / 10} h`;

/** "55 °C · 6 h", as a run's row reads on the right. */
export function runValue(run: DryingRun): string {
  const parts = [run.temperature_celsius === null ? null : `${run.temperature_celsius} °C`, hoursText(run.hours)];
  return parts.filter(Boolean).join(" · ");
}

/** "8 Dec · Sunlu dryer" or "2 Dec · Somewhere else". */
export const runTitle = (run: DryingRun) => `${shortDay(run.started_at)} · ${run.place?.name ?? "Somewhere else"}`;

/** "#21 Cherry Red and #30 Aquamarine". */
export function runSpools(run: DryingRun): string {
  const names = run.spools.map((spool) => `#${spool.number}${spool.color ? ` ${spool.color}` : ""}`);
  return names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names.at(-1)}` : (names[0] ?? "");
}

/** "8 Dec 20:00": when a run ended. */
export const runEnd = (startedAt: string, hours: number) =>
  dayAndTime(new Date(new Date(startedAt).getTime() + hours * 3_600_000).toISOString());

/** "JAYO PLA+ 2.0 · catalog 50 °C for 6 h", as a picked spool reads in Record drying. */
export function pickedDetail(spool: DryingSpool): string {
  const filament = spool.filament ? `${spool.filament.brand} ${spool.filament.name}` : "Not in the catalog";
  const catalog = catalogText(spool.filament?.drying ?? null);
  return catalog ? `${filament} · catalog ${catalog}` : filament;
}

function catalogText(dry: Drying): string | null {
  if (!dry || (dry.temperature === null && dry.hours === null)) return null;
  if (dry.temperature !== null && dry.hours !== null) return `${dry.temperature} °C for ${dry.hours} h`;
  return dry.temperature !== null ? `${dry.temperature} °C` : `${dry.hours} h`;
}

/** What Record drying suggests for the spools in a run, and why. */
export type Suggestion = { temperature: number | null; hours: number | null; cooler: string[] };

/**
 * The lowest catalog temperature of the spools, so none softens, and the longest catalog time.
 * `cooler` names each spool whose catalog asks for more heat than that: "#30 Aquamarine’s catalog
 * says 60 °C". Null when no spool's catalog says how to dry it.
 */
export function suggestion(spools: DryingSpool[]): Suggestion | null {
  const dried = spools.map((spool) => ({ spool, dry: spool.filament?.drying ?? null }));
  const temperatures = dried.flatMap(({ dry }) => (dry?.temperature == null ? [] : [dry.temperature]));
  const hours = dried.flatMap(({ dry }) => (dry?.hours == null ? [] : [dry.hours]));
  if (!temperatures.length && !hours.length) return null;
  const temperature = temperatures.length ? Math.min(...temperatures) : null;
  const cooler = dried
    .filter(({ dry }) => temperature !== null && dry?.temperature != null && dry.temperature > temperature)
    .map(
      ({ spool, dry }) =>
        `#${spool.number} ${spool.color?.name ?? "Unknown color"}’s catalog says ${dry?.temperature} °C`,
    );
  return { temperature, hours: hours.length ? Math.max(...hours) : null, cooler };
}

/** "Suggested: 50 °C for 8 h". */
export function suggestionTitle(suggested: Suggestion): string {
  return `Suggested: ${catalogText({ temperature: suggested.temperature, hours: suggested.hours })}`;
}

/** Why the suggestion is what it is, with each spool it runs cool for. */
export function suggestionWhy(suggested: Suggestion): string {
  const why = "The lowest temperature of the spools in it, so none softens, and the longest time.";
  if (!suggested.cooler.length || suggested.temperature === null) return why;
  return `${why} ${suggested.cooler.join("; ")}; at ${suggested.temperature} °C it may need longer.`;
}
