import { useQuery } from "@tanstack/react-query";
import { useRef } from "react";
import { keys, pollEvery, workshopClient } from "./query";
import type { Reading } from "./readings";

/** "This print" runs from the current job's start; the others reach back that far from now. */
export type Range = "print" | "6h" | "24h" | "48h" | "7d";

/** The ranges besides This print, in the order the panel offers them. */
export const RANGES: { range: Range; label: string }[] = [
  { range: "6h", label: "6 h" },
  { range: "24h", label: "24 h" },
  { range: "48h", label: "48 h" },
  { range: "7d", label: "7 d" },
];

export type Point = { at: number; value: number | null; target: number | null };

/** One series' sampled readings, as the printer service keeps them (ADR 0013; times in Unix seconds). */
export type History = {
  from: number;
  to: number;
  /** When the current job started, or null when there is none. */
  job_started: number | null;
  /** In time order; a null value is a gap, where the line breaks. */
  points: Point[];
  stats: { now: number; avg: number; min: number; max: number } | null;
};

/** How often an open graph fetches again while the stream is down: as often as a printer is sampled. */
export const REFRESH_MS = 60_000;

/** The series a temperature tile's graph shows: its heater, or `nozzle` on a printer with one unnamed toolhead. */
export function heaterSeries(reading: Reading) {
  return reading.heater ?? reading.label.toLowerCase();
}

export function fanSeries(label: string) {
  return `fan:${label}`;
}

async function readHistory(url: string): Promise<History> {
  const response = await fetch(url, { credentials: "same-origin", headers: { Accept: "application/json" } });
  if (!response.ok) throw new Error(`history ${response.status}`);
  return (await response.json()) as History;
}

/**
 * Fetches one series while its panel is open, and again whenever its printer has a new sample: the
 * change stream says so, or, while it is down, every minute. Keeps the series' last answer while
 * the next is on its way, and when it fails, so the graph does not blink; a range that cannot be
 * read keeps the range shown before, as it always has. Another printer or series never shows the
 * last one's graph. `null` until the first answer.
 */
export function useHistory(printerId: string, series: string, range: Range) {
  const url = `/api/printers/${encodeURIComponent(printerId)}/history?series=${encodeURIComponent(series)}&range=${range}`;
  const query = useQuery(
    {
      queryKey: [...keys.history(printerId), series, range],
      queryFn: () => readHistory(url),
      refetchInterval: pollEvery(REFRESH_MS),
    },
    workshopClient,
  );
  const of = `${printerId}\n${series}`;
  const last = useRef<{ of: string; history: History } | null>(null);
  if (query.data) last.current = { of, history: query.data };
  return last.current?.of === of ? last.current.history : null;
}

/**
 * Three or four round ticks that cover every value and target, from 0 for a fan's percent.
 * A flat line still gets a span, so it does not sit on an edge.
 */
export function ticks(values: number[], percent: boolean): number[] {
  if (percent) return [0, 50, 100];
  if (values.length === 0) return [0, 50, 100];
  let low = Math.min(...values);
  let high = Math.max(...values);
  if (high - low < 10) {
    low -= 5;
    high += 5;
  }
  const raw = (high - low) / 3;
  const magnitude = 10 ** Math.floor(Math.log10(raw));
  // The first round step that is at least a third of the span and, rounded out to whole steps,
  // still covers it in three of them.
  const covers = (each: number) => Math.ceil(high / each) * each - Math.floor(low / each) * each <= 3 * each + 1e-9;
  const step =
    [1, 2, 2.5, 5, 10, 20].map((each) => each * magnitude).find((each) => each >= raw && covers(each)) ??
    20 * magnitude;
  const first = Math.floor(low / step) * step;
  const last = Math.ceil(high / step) * step;
  const list: number[] = [];
  for (let tick = first; tick <= last + step / 1000; tick += step) list.push(Math.round(tick * 100) / 100);
  return list;
}

/** "19:07": the hour and minute in the viewer's time zone. */
export function clock(seconds: number) {
  const date = new Date(seconds * 1000);
  return `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`;
}

const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const DAY = 24 * 60 * 60;

/**
 * A time on a graph covering `span` seconds: "19:07" for a day or less, "Tue 18:00" for two days,
 * and "Thu" for longer, in the viewer's time zone.
 */
export function tick(seconds: number, span: number) {
  if (span <= DAY) return clock(seconds);
  const day = DAYS[new Date(seconds * 1000).getDay()] ?? "";
  return span <= 2 * DAY ? `${day} ${clock(seconds)}` : day;
}

/** A sample's time, with its day once the graph covers more than a day: "19:07" or "Thu 19:07". */
export function stamp(seconds: number, span: number) {
  return span <= DAY ? clock(seconds) : `${DAYS[new Date(seconds * 1000).getDay()]} ${clock(seconds)}`;
}

/**
 * Each stretch with no readings, from the last reading before it to the first after it, or to `to`
 * when the readings stopped and have not started again.
 */
export function gaps(points: Point[], to: number): [number, number][] {
  const out: [number, number][] = [];
  points.forEach((point, index) => {
    const before = points[index - 1];
    const after = points[index + 1];
    const end = after ? after.value != null && after.at : to;
    if (point.value == null && before?.value != null && end !== false) out.push([before.at, end]);
  });
  return out;
}

/**
 * The line's runs: each a list of points with a value, broken where the series had none.
 */
export function runs(points: Point[]): Point[][] {
  const out: Point[][] = [];
  let run: Point[] = [];
  for (const point of points) {
    if (point.value == null) {
      if (run.length > 0) out.push(run);
      run = [];
    } else run.push(point);
  }
  if (run.length > 0) out.push(run);
  return out;
}
