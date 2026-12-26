import type { Mutation, Resource } from "@prism3d/shared/runtime";
import { host, json, listOf, record, SettingsReadError, text } from "../sign-in/session";

interface Upgrade {
  readonly breaking_changes: boolean;
  readonly backup_required: boolean;
  readonly supported_from: readonly string[];
  readonly migration: string;
  readonly manual_steps: string;
  readonly recovery: string;
}

export interface Release {
  readonly version: string;
  readonly notes: string;
  readonly upgrade: Upgrade;
}

export interface Result {
  readonly checked_at: string;
  readonly stale: boolean;
  readonly update: Release | null;
}

export interface ReleaseSettings {
  readonly enabled: boolean;
  readonly installed: string | null;
  readonly result: Result | null;
}

function nonempty(value: unknown): value is string {
  return text(value) && value.trim() !== "";
}

function upgrade(value: unknown): value is Upgrade {
  return (
    record(value) &&
    typeof value["breaking_changes"] === "boolean" &&
    typeof value["backup_required"] === "boolean" &&
    listOf(value["supported_from"], nonempty) &&
    nonempty(value["migration"]) &&
    nonempty(value["manual_steps"]) &&
    nonempty(value["recovery"])
  );
}

// ADR 0032: public calendar versions, with room for the v prefix in a 128-character tag.
const MAX_VERSION_LENGTH = 127;
const PUBLIC_VERSION = /^[1-9]\d{3}\.(?:[1-9]|1[0-2])\.(?:0|[1-9]\d*)(?:-(?:alpha|beta)\.[1-9]\d*)?$/;

function release(value: unknown): value is Release {
  if (!record(value)) return false;
  const version = value["version"];
  return (
    text(version) &&
    version.length <= MAX_VERSION_LENGTH &&
    PUBLIC_VERSION.test(version) &&
    value["notes"] === `https://github.com/prism3d-app/prism3d/releases/tag/v${version}` &&
    upgrade(value["upgrade"])
  );
}

function result(value: unknown): value is Result {
  return (
    record(value) &&
    text(value["checked_at"]) &&
    /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$/i.test(value["checked_at"]) &&
    Number.isFinite(Date.parse(value["checked_at"])) &&
    typeof value["stale"] === "boolean" &&
    (value["update"] === null || release(value["update"]))
  );
}

function valid(value: unknown): value is ReleaseSettings {
  return (
    record(value) &&
    typeof value["enabled"] === "boolean" &&
    (value["installed"] === null || nonempty(value["installed"])) &&
    (value["result"] === null || result(value["result"]))
  );
}

const PATH = "settings/release-updates";

export const releases: Resource<ReleaseSettings> = {
  owner: host,
  key: ["release-updates"],
  reportRefreshing: true,
  async read({ request, session }) {
    // Runtime readers can reattach before the previous Settings visit has disconnected.
    if (session.access.role !== "admin") throw new SettingsReadError(403);
    const response = await request(PATH);
    if (!response.ok) throw new SettingsReadError(response.status);
    const body = await json(response);
    if (!valid(body)) throw new Error("Invalid release settings");
    return body;
  },
};

export type Action = "enable" | "disable" | "check";
export type Outcome =
  | { readonly kind: "saved"; readonly data: ReleaseSettings }
  | { readonly kind: "denied" | "failed" };

export const changeReleases: Mutation<Action, Outcome> = {
  owner: host,
  record: () => releases.key,
  async write(action, { request }) {
    const check = action === "check";
    const response = await request(check ? `${PATH}/check` : PATH, {
      method: check ? "POST" : "PUT",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(check ? {} : { enabled: action === "enable" }),
    });
    if (response.status === 401 || response.status === 403) return { kind: "denied" };
    const body = response.ok ? await json(response) : null;
    return valid(body) ? { kind: "saved", data: body } : { kind: "failed" };
  },
  effects(outcome, _action, cache) {
    if (outcome.kind === "saved") cache.replace(releases, outcome.data);
  },
};
