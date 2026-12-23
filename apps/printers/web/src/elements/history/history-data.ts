import type { ReadValue, Resource } from "@prism3d/shared/runtime";
import { printersOwner } from "../../fleet-data/resources";
import { number, record } from "../../fleet-data/wire";

/** This print runs from the job's start; the others reach back that far from now. */
export type HistoryRange = "print" | "6h" | "24h" | "48h" | "7d";
export type HistoryUnit = "°" | "%";

export interface Point {
  readonly at: number;
  readonly value: number | null;
  readonly target: number | null;
}

interface Stats {
  readonly now: number;
  readonly avg: number;
  readonly min: number;
  readonly max: number;
}

/** Times are in Unix seconds. Points are in time order, with null values marking gaps. */
export interface History {
  readonly from: number;
  readonly to: number;
  readonly job_started: number | null;
  readonly points: readonly Point[];
  readonly stats: Stats | null;
}

type HistoryFailure = "signed-out" | "unavailable" | "invalid" | "request";

class HistoryError extends Error {
  constructor(readonly kind: HistoryFailure) {
    super(kind);
  }
}

function optionalNumber(value: unknown): value is number | null {
  return value === null || number(value);
}

function point(value: unknown): value is Point {
  return record(value) && number(value["at"]) && optionalNumber(value["value"]) && optionalNumber(value["target"]);
}

function stats(value: unknown): value is Stats | null {
  return value === null || (record(value) && ["now", "avg", "min", "max"].every((key) => number(value[key])));
}

function history(value: unknown): value is History {
  return (
    record(value) &&
    number(value["from"]) &&
    number(value["to"]) &&
    optionalNumber(value["job_started"]) &&
    Array.isArray(value["points"]) &&
    value["points"].every(point) &&
    stats(value["stats"])
  );
}

async function decode(response: Response): Promise<History> {
  if (response.status === 401) throw new HistoryError("signed-out");
  if (response.status === 403 || response.status === 404) throw new HistoryError("unavailable");
  if (!response.ok) throw new HistoryError("request");
  const value: unknown = await response.json();
  if (!history(value)) throw new HistoryError("invalid");
  return value;
}

export function historyResource(printerId: string, series: string, range: HistoryRange): Resource<History> {
  return {
    owner: printersOwner,
    key: ["history", printerId, series, range],
    staleTime: Number.POSITIVE_INFINITY,
    // Observation samples arrive once per minute. The runtime polls only when its stream is down.
    pollWhileDisconnected: 60_000,
    async read({ request }) {
      return decode(
        await request(`${encodeURIComponent(printerId)}/history?series=${encodeURIComponent(series)}&range=${range}`, {
          headers: { Accept: "application/json" },
        }),
      );
    },
  };
}

type HiddenHistory = "loading" | "failed" | "signed-out" | "not-installed" | "unavailable";
export type HistoryView =
  | { readonly status: HiddenHistory; readonly data?: never }
  | { readonly status: "ready" | "retained" | "stale"; readonly data: History };

/** Only a range change within the same printer, series and verified session may keep a previous answer. */
export function historyView(read: ReadValue<History> | undefined, previous: History | undefined): HistoryView {
  if (read?.status === "ready") return { status: "ready", data: read.data };
  if (read?.status === "failed") {
    const kind = read.error instanceof HistoryError ? read.error.kind : undefined;
    if (kind === "signed-out" || kind === "unavailable") return { status: kind };
    const data = read.data ?? previous;
    return data ? { status: "stale", data } : { status: "failed" };
  }
  if (read?.status === "signed-out" || read?.status === "not-installed") return { status: read.status };
  return previous ? { status: "retained", data: previous } : { status: "loading" };
}
