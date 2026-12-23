import type { HistoryUnit, Point } from "./history-data";

/** Three or four round ticks that cover every reading and target. A flat line still gets a span. */
export function ticks(values: readonly number[], percent: boolean): number[] {
  if (percent || values.length === 0) return [0, 50, 100];
  let low = Math.min(...values);
  let high = Math.max(...values);
  if (high - low < 10) {
    low -= 5;
    high += 5;
  }
  const raw = (high - low) / 3;
  const magnitude = 10 ** Math.floor(Math.log10(raw));
  // The first round step that covers the span in three segments, even after rounding out.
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
function clock(seconds: number) {
  const date = new Date(seconds * 1000);
  return `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`;
}

const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const DAY = 24 * 60 * 60;

/** A time on the axis: time for a day or less, day and time for two days, just the day for longer. */
export function tick(seconds: number, span: number) {
  if (span <= DAY) return clock(seconds);
  const day = DAYS[new Date(seconds * 1000).getDay()] ?? "";
  return span <= 2 * DAY ? `${day} ${clock(seconds)}` : day;
}

/** A sample's time, with its day once the graph covers more than a day. */
export function stamp(seconds: number, span: number) {
  return span <= DAY ? clock(seconds) : `${DAYS[new Date(seconds * 1000).getDay()]} ${clock(seconds)}`;
}

/** A gap is bounded by readings, or by the range end if the readings did not start again. */
export function gaps(points: readonly Point[], to: number): [number, number][] {
  const out: [number, number][] = [];
  points.forEach((point, index) => {
    const before = points[index - 1];
    const after = points[index + 1];
    const end = after ? after.value != null && after.at : to;
    if (point.value == null && before?.value != null && end !== false) out.push([before.at, end]);
  });
  return out;
}

export type ReadingPoint = Point & { readonly value: number };

export function hasReading(point: Point): point is ReadingPoint {
  return point.value !== null;
}

/** Split the plot into uninterrupted runs of readings. */
export function runs(points: readonly Point[]): ReadingPoint[][] {
  const out: ReadingPoint[][] = [];
  let run: ReadingPoint[] = [];
  for (const point of points) {
    if (hasReading(point)) run.push(point);
    else if (run.length > 0) {
      out.push(run);
      run = [];
    }
  }
  if (run.length > 0) out.push(run);
  return out;
}

export function nearestReading(points: readonly ReadingPoint[], at: number): ReadingPoint | undefined {
  let best: ReadingPoint | undefined;
  for (const point of points) {
    if (!best || Math.abs(point.at - at) < Math.abs(best.at - at)) best = point;
  }
  return best;
}

export function sampleValue(value: number, unit: HistoryUnit) {
  return unit === "%" ? `${Math.round(value)}%` : `${Math.round(value * 10) / 10}°`;
}

type Scale = (value: number) => number;

/** Target and fan steps hold each value until the next one, as a setting does. */
export function trace(run: readonly ReadingPoint[], x: Scale, y: Scale, step: boolean) {
  return run
    .map(({ at, value }, index) => {
      if (index === 0) return `M${x(at)},${y(value)}`;
      return step ? `H${x(at)}V${y(value)}` : `L${x(at)},${y(value)}`;
    })
    .join("");
}
