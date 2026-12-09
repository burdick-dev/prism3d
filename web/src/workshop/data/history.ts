import { useEffect, useState } from "react";
import type { Reading } from "./printers";

/** "This print" runs from the current job's start; "24 h" is the last day. */
export type Range = "print" | "day";

export type Point = { at: number; value: number | null; target: number | null };

/** One series' recent readings, as the printer service keeps them in memory (times in Unix seconds). */
export type History = {
  /** When the printer service started; nothing before it is known. */
  started: number;
  from: number;
  to: number;
  /** When the current job started, or null when there is none. */
  job_started: number | null;
  /** In time order; a null value is a gap, where the line breaks. */
  points: Point[];
  stats: { now: number; avg: number; min: number; max: number } | null;
};

/** How often an open graph fetches again: as often as the service keeps a reading during a print. */
export const REFRESH_MS = 10_000;

/** The series a temperature tile's graph shows: its heater, or `nozzle` on a printer with one unnamed toolhead. */
export function heaterSeries(reading: Reading) {
  return reading.heater ?? reading.label.toLowerCase();
}

export function fanSeries(label: string) {
  return `fan:${label}`;
}

/**
 * Fetches one series while its panel is open, and again every 10 seconds. Keeps the last answer
 * while the next is on its way, so the graph does not blink. `null` until the first answer.
 */
export function useHistory(printerId: string, series: string, range: Range) {
  const [history, setHistory] = useState<History | null>(null);
  useEffect(() => {
    let live = true;
    /** The newest request; an older answer that arrives after it, or after a range change, is dropped. */
    let latest = 0;
    const url = `/api/printers/${encodeURIComponent(printerId)}/history?series=${encodeURIComponent(series)}&range=${range}`;
    async function load() {
      const request = ++latest;
      try {
        const response = await fetch(url, { credentials: "same-origin", headers: { Accept: "application/json" } });
        if (!response.ok) return;
        const answer = (await response.json()) as History;
        if (live && request === latest) setHistory(answer);
      } catch {
        // The next refresh tries again; the graph keeps what it showed.
      }
    }
    void load();
    const timer = window.setInterval(() => void load(), REFRESH_MS);
    return () => {
      live = false;
      window.clearInterval(timer);
    };
  }, [printerId, series, range]);
  return history;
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
