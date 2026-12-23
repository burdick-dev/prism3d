import type { Mutation, RequestContext } from "@prism3d/shared/runtime";
import { affected, filament } from "./changes";
import { keys, resource } from "./query";
import { answer } from "./request";

export type Detection = { start_watts: number; standby_watts: number; start_seconds: number; stop_seconds: number };
export type Visit = { code: string; started_at: string; ended_at: string | null };
export type Targets = {
  target_temperature_celsius: number | null;
  target_seconds: number | null;
  peak_temperature_celsius: number | null;
};
export type Plan = {
  spools: string[];
  target_temperature_celsius: number;
  target_hours: number;
  detected_id?: string | undefined;
};
export type Session = Targets & {
  id: string;
  revision: string;
  status: "active" | "review" | "recorded";
  reason: "interrupted" | "unassigned" | null;
  started_at: string;
  ended_at: string | null;
  detected_start: string | null;
  detected_end: string | null;
  last_reading: string | null;
  power_interrupted: boolean;
  corrected: boolean;
  watts: number | null;
  peak_watts: number | null;
  energy_kwh: number | null;
  spools: Visit[];
};
export type Dryer = {
  power_linked: boolean;
  meter_name: string | null;
  config: Detection | null;
  sessions: Session[];
};
export type Correction = { started_at: string; ended_at: string; spools: (Visit & { ended_at: string })[] };

const path = (code: string) => `/api/filament/automatic-drying/${encodeURIComponent(code)}`;

function object(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

const nullableText = (value: unknown) => value === null || typeof value === "string";
const nullableNumber = (value: unknown) => value === null || (typeof value === "number" && Number.isFinite(value));
const instant = (value: unknown) => typeof value === "string" && Number.isFinite(Date.parse(value));
const nullableInstant = (value: unknown) => value === null || instant(value);

function isDetection(value: unknown): value is Detection {
  return (
    object(value) &&
    ["start_watts", "standby_watts", "start_seconds", "stop_seconds"].every(
      (field) => typeof value[field] === "number" && Number.isFinite(value[field]),
    )
  );
}

function isVisit(value: unknown): value is Visit {
  return (
    object(value) &&
    typeof value["code"] === "string" &&
    instant(value["started_at"]) &&
    nullableInstant(value["ended_at"])
  );
}

function sessionIdentity(value: Record<string, unknown>) {
  return (
    typeof value["id"] === "string" &&
    typeof value["revision"] === "string" &&
    ["active", "review", "recorded"].some((status) => status === value["status"]) &&
    [null, "interrupted", "unassigned"].some((reason) => reason === value["reason"])
  );
}

function sessionTimes(value: Record<string, unknown>) {
  return (
    instant(value["started_at"]) &&
    ["ended_at", "detected_start", "detected_end", "last_reading"].every((field) => nullableInstant(value[field]))
  );
}

function isSession(value: unknown): value is Session {
  return (
    object(value) &&
    sessionIdentity(value) &&
    sessionTimes(value) &&
    typeof value["power_interrupted"] === "boolean" &&
    typeof value["corrected"] === "boolean" &&
    [
      "watts",
      "peak_watts",
      "energy_kwh",
      "target_temperature_celsius",
      "target_seconds",
      "peak_temperature_celsius",
    ].every((field) => nullableNumber(value[field])) &&
    Array.isArray(value["spools"]) &&
    value["spools"].every(isVisit)
  );
}

function isDryer(value: unknown): value is Dryer {
  return (
    object(value) &&
    typeof value["power_linked"] === "boolean" &&
    nullableText(value["meter_name"]) &&
    (value["config"] === null || isDetection(value["config"])) &&
    Array.isArray(value["sessions"]) &&
    value["sessions"].every(isSession)
  );
}

async function getDryer(code: string, context: RequestContext) {
  const response = await answer(path(code), { headers: { Accept: "application/json" } }, context);
  if (!response.ok) throw new Error("Drying sessions could not be read.");
  const dryer: unknown = await response.json();
  if (!isDryer(dryer)) throw new Error("Invalid drying sessions answer");
  return dryer;
}

export const dryerResource = (code: string) => resource(keys.dryer(code), (context) => getDryer(code, context));

export type DryerChange =
  | { config: Detection | null }
  | { plan: Plan }
  | { finish: Session; finished_at?: string }
  | { session: Session; correction: Correction | null };

async function write(code: string, change: DryerChange, context: RequestContext) {
  const base = path(code);
  const assisted = `/api/filament/assisted-drying/${encodeURIComponent(code)}`;
  function send(method: string, url: string, body?: unknown) {
    return answer(
      url,
      {
        method,
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify(body),
      },
      context,
    );
  }
  if ("plan" in change) return send("POST", assisted, change.plan);
  if ("finish" in change) {
    return send("POST", `${assisted}/${encodeURIComponent(change.finish.id)}/finish`, {
      revision: change.finish.revision,
      finished_at: change.finished_at,
    });
  }
  if ("config" in change) return send(change.config ? "PUT" : "DELETE", base, change.config ?? undefined);
  const { session, correction } = change;
  const url = `${base}/${encodeURIComponent(session.id)}`;
  return correction
    ? send("PUT", url, { revision: session.revision, ...correction })
    : send("DELETE", `${url}?${new URLSearchParams({ revision: session.revision })}`);
}

type Outcome = { ok: true } | { ok: false; code: "conflict" | "save_failed"; error: string };

/** A conflict refreshes the detector, never silently upgrades the revision in a draft. */
export function dryerMutation(code: string): Mutation<DryerChange, Outcome> {
  return {
    owner: filament,
    record: () => keys.dryer(code),
    async write(change, context) {
      const response = await write(code, change, context);
      if (response?.ok) return { ok: true };
      if (response?.status === 409) {
        return {
          ok: false,
          code: "conflict",
          error: "The session is running or changed. Close and reopen to check the latest details.",
        };
      }
      const answer: unknown = await response?.json().catch(() => null);
      const error = object(answer) && typeof answer["error"] === "string" && answer["error"];
      return { ok: false, code: "save_failed", error: error || "The change could not be saved. Try again." };
    },
    effects(answer, change, cache) {
      if (!answer.ok && answer.code !== "conflict") return;
      if (!answer.ok || "config" in change) cache.invalidate(keys.dryer(code));
      else cache.invalidate(...affected("places", [code]));
    },
  };
}
