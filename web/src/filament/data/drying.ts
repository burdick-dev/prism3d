// Drying runs through the filament service (#123 step 5.6), and how Record drying, Edit drying and
// the Drying card read them. Nothing here renders.

import type { Targets } from "./automatic-drying";
import type { Drying } from "./catalog";
import { type Changed, send } from "./spool-changes";
import { listedText, spoolName } from "./spool-names";
import type { FilamentName, SpoolColor } from "./spools";

/** A run as a spool's Drying card lists it. */
export type DryingRun = Targets & {
  id: string;
  /** The dryer, or null for somewhere else. */
  place: { code: string; name: string } | null;
  started_at: string;
  temperature_celsius: number | null;
  /** How long it dried; null while an AMS is still drying it. */
  hours: number | null;
  notes: string | null;
  /** When it was recorded or last corrected. */
  updated_at: string;
  /** Whether an AMS recorded it, rather than a person. A person cannot edit it. */
  from_ams: boolean;
  automatic_session_id: string | null;
  detected_finish: boolean;
  corrected: boolean;
  session_peak_watts: number | null;
  session_energy_kwh: number | null;
  /** The AMS as its printer names it, such as "AMS 3H", for a run an AMS recorded. */
  unit: string | null;
  /** Every spool in the run, in the order they were added. */
  spools: { code: string; color: string | null }[];
};

/** How hot, how long and when: what both dialogs send. */
export type Timing = { temperature_celsius: number; hours: number; started_at: string };

export type NewRun = Timing & { place: string | null; spools: string[]; notes: string | null };

export const recordDrying = (run: NewRun): Promise<Changed<{ id: string }>> =>
  send<{ id: string }>("POST", "/api/filament/drying", run);

export const editDrying = (id: string, timing: Timing): Promise<Changed<null>> =>
  send<null>("PATCH", `/api/filament/drying/${encodeURIComponent(id)}`, timing);

/** A spool Record drying can hold: its code, color and the catalog's drying for its filament. */
export type DryingSpool = {
  code: string;
  color: SpoolColor | null;
  filament: FilamentName | null;
};

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/** "Dec 8", in the person's own time zone. */
export function shortDay(iso: string): string {
  const date = new Date(iso);
  return `${MONTHS[date.getMonth()]} ${date.getDate()}`;
}

const two = (value: number) => String(value).padStart(2, "0");

/** "Dec 8 20:00". */
export function dayAndTime(iso: string): string {
  return `${shortDay(iso)} ${clock(iso)}`;
}

export function clock(iso: string, seconds = false): string {
  const date = new Date(iso);
  return `${two(date.getHours())}:${two(date.getMinutes())}${seconds ? `:${two(date.getSeconds())}` : ""}`;
}

/** The value a datetime-local field shows for `iso`, in the person's own time zone. */
export function localInput(iso: string, seconds = false): string {
  const date = new Date(iso);
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}T${clock(iso, seconds)}`;
}

/** Use elapsed time, not rounded decimal hours or time with the heater on. */
export function elapsed(seconds: number) {
  if (seconds < 60) return seconds < 1 ? "Less than 1 s" : `${Math.floor(seconds)} s`;
  const minutes = Math.floor(seconds / 60);
  return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${two(minutes % 60)} min`;
}

export const energyText = (kwh: number) => `${Number(kwh.toPrecision(5))} kWh`;

export function measured(peak: number | null, energy: number | null) {
  return [peak === null ? null : `Session peak ${peak} W`, energy === null ? null : energyText(energy)]
    .filter(Boolean)
    .join(" · ");
}

export function span(start: string, end: string) {
  const seconds = Date.parse(end) - Date.parse(start) < 60_000;
  const day = new Date(start).toDateString() === new Date(end).toDateString() ? "" : `${shortDay(end)} `;
  return `${clock(start, seconds)} to ${day}${clock(end, seconds)}`;
}

/** "6 h", "4.5 h". */
export const hoursText = (hours: number) => `${Math.round(hours * 10) / 10} h`;

/** "1 h 20 m" or "45 m": how long a run has gone on at `now`. */
export function soFar(startedAt: string, now: Date): string {
  const minutes = Math.max(0, Math.floor((now.getTime() - new Date(startedAt).getTime()) / 60_000));
  const hours = Math.floor(minutes / 60);
  return hours ? `${hours} h ${minutes % 60} m` : `${minutes % 60} m`;
}

/** "55 °C · 6 h", or "55 °C · 1 h 20 m so far" while an AMS still dries it, as a run's row reads on the right. */
export function runValue(run: DryingRun, now = new Date()): string {
  if (run.automatic_session_id && run.hours !== null) return elapsed(run.hours * 3600);
  const length = run.hours === null ? `${soFar(run.started_at, now)} so far` : hoursText(run.hours);
  const parts = [run.temperature_celsius === null ? null : `${run.temperature_celsius} °C`, length];
  return parts.filter(Boolean).join(" · ");
}

/**
 * "Dec 8 · Sunlu dryer" or "Dec 2 · Somewhere else". A run an AMS is still drying reads "Today · AMS 3H":
 * the AMS as its printer names it (Figma 266:2636).
 */
export function runTitle(run: DryingRun, now = new Date()): string {
  if (run.hours === null && run.unit) {
    const today = new Date(run.started_at).toDateString() === now.toDateString();
    return `${today ? "Today" : shortDay(run.started_at)} · ${run.unit}`;
  }
  return `${shortDay(run.started_at)} · ${run.place?.name ?? "Somewhere else"}`;
}

/** Who recorded a run, as the line under its title says (Figma 266:2636, 143:2387; phone 266:2668, 144:2321). */
export function runSource(run: DryingRun, narrow: boolean): string {
  if (run.target_seconds) {
    const finish = run.detected_finish ? "finished by detected standby" : "finished by hand";
    return `Assisted · ${finish}${run.corrected ? " · times corrected" : ""}`;
  }
  if (run.automatic_session_id) return `Detected automatically${run.corrected ? " · times corrected" : ""}`;
  if (!run.from_ams) return "Typed by a person";
  if (run.hours === null) return "Drying now · from the AMS";
  return narrow ? "From the AMS" : "Recorded from the AMS";
}

/** "Cherry Red · M2FZC and Aquamarine · B3XR9". */
export function runSpools(run: DryingRun): string {
  const names = run.spools.map((spool) => listedText(spool.color, spool.code));
  return names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names.at(-1)}` : (names[0] ?? "");
}

/** "Dec 8 20:00": when a run ended. */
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
 * `cooler` names each spool whose catalog asks for more heat than that: "The catalog says 60 °C
 * for spool B3XR9 (Elegoo PLA Aquamarine)". Null when no spool's catalog says how to dry it.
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
        `The catalog says ${dry?.temperature} °C for spool ${spoolName(spool.code, spool.filament, spool.color?.name)}`,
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
