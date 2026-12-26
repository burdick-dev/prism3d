import type { BrowserRuntime, Resource } from "@prism3d/shared/runtime";
import { host, json, record, SettingsReadError, text } from "../sign-in/session";

export type Bytes = string;
export type DestinationId = string;
export type Warning = { kind: "off" } | { kind: "bytes"; value: Bytes } | { kind: "percent"; value: number };
export interface Capacity {
  readonly charged_bytes: Bytes;
  readonly pending_bytes: Bytes;
  readonly available_bytes: Bytes;
  readonly free_bytes: Bytes | null;
  readonly quota_bytes: Bytes | null;
  readonly admin_quota_bytes: Bytes | null;
  readonly deployment_limit_bytes: Bytes | null;
  readonly warning: Warning;
  readonly low: boolean | null;
}

interface Version {
  readonly id: string;
  readonly revision: string;
}
export interface Destination extends Version {
  readonly name: string;
  readonly kind: "local" | "mount" | "s3";
  readonly removable: boolean;
  readonly health: "available" | "unavailable" | "wrong_root" | "unknown";
  readonly capacity: Capacity | null;
}
export interface Transition {
  readonly destination_id: DestinationId;
  readonly trigger: "age_seconds" | "available_bytes";
  readonly value: string;
}
export interface Rule {
  readonly name: string;
  readonly initial_id: DestinationId;
  readonly transition: Transition | null;
}
export interface Policy extends Rule, Version {}
export interface StorageSettings {
  readonly transfers?: { pending: number; switched: number; readers: number } | undefined;
  readonly project_moves?:
    | { waiting: number; admitted: number; blocked: number; incomplete: number; switched: number }
    | undefined;
  readonly projects: { revision: string; default_id: DestinationId | null } | null;
  readonly suggestion: Version | null;
  readonly roots: readonly string[];
  readonly can_add_s3: boolean;
  readonly locations: readonly Destination[];
  readonly policies: readonly Policy[];
}

interface Keys {
  access_key_id: string;
  secret_access_key: string;
}
export type Change =
  | { action: "add_filesystem"; name: string; root: string }
  | ({ action: "add_s3"; name: string; endpoint: string | null; region: string; bucket: string } & Keys)
  | ({ action: "rotate" } & Version & Keys)
  | ({ action: "rename"; name: string } & Version)
  | ({ action: "quota"; bytes: Bytes | null } & Version)
  | ({ action: "warning"; warning: Warning } & Version)
  | ({ action: "save_policy"; id: string | null; revision: string | null } & Rule)
  | ({ action: "make_default" | "suggest" | "remove" | "remove_policy" } & Version);

function requireValid(condition: unknown): asserts condition {
  if (!condition) throw new TypeError("Invalid storage settings");
}

function label(value: unknown) {
  requireValid(text(value) && value.trim());
  return value;
}

function bytes(value: unknown) {
  requireValid(text(value) && /^\d{1,20}$/.test(value));
  return value;
}

function optionalBytes(value: unknown) {
  return value === null ? null : bytes(value);
}

function warning(value: unknown): Warning {
  requireValid(record(value));
  const { kind, value: amount } = value;
  if (kind === "off") return { kind };
  if (kind === "bytes") return { kind, value: bytes(amount) };
  requireValid(
    kind === "percent" && typeof amount === "number" && Number.isInteger(amount) && amount >= 1 && amount <= 100,
  );
  return { kind, value: amount };
}

function capacity(value: unknown): Capacity | null {
  if (value === null) return null;
  requireValid(record(value));
  const { low } = value;
  requireValid(low === null || typeof low === "boolean");
  return {
    charged_bytes: bytes(value["charged_bytes"]),
    pending_bytes: bytes(value["pending_bytes"]),
    available_bytes: bytes(value["available_bytes"]),
    free_bytes: optionalBytes(value["free_bytes"]),
    quota_bytes: optionalBytes(value["quota_bytes"]),
    admin_quota_bytes: optionalBytes(value["admin_quota_bytes"]),
    deployment_limit_bytes: optionalBytes(value["deployment_limit_bytes"]),
    warning: warning(value["warning"]),
    low,
  };
}

function destination(value: unknown): Destination {
  requireValid(record(value));
  const { id, name, revision, kind, removable, health } = value;
  requireValid(kind === "local" || kind === "mount" || kind === "s3");
  requireValid(health === "available" || health === "unavailable" || health === "wrong_root" || health === "unknown");
  requireValid(typeof removable === "boolean");
  return {
    id: label(id),
    name: label(name),
    revision: label(revision),
    kind,
    removable,
    health,
    capacity: capacity(value["capacity"]),
  };
}

function transition(value: unknown): Transition | null {
  if (value === null) return null;
  requireValid(record(value));
  const { trigger, destination_id, value: amount } = value;
  requireValid(trigger === "available_bytes" || trigger === "age_seconds");
  requireValid(text(amount) && (trigger === "age_seconds" ? /^\d{1,20}(\.\d{1,9})?$/ : /^\d{1,20}$/).test(amount));
  return { destination_id: label(destination_id), trigger, value: amount };
}

function policy(value: unknown): Policy {
  requireValid(record(value));
  const { id, name, revision, initial_id } = value;
  return {
    id: label(id),
    name: label(name),
    revision: label(revision),
    initial_id: label(initial_id),
    transition: transition(value["transition"]),
  };
}

function root(value: unknown) {
  const key = label(value);
  requireValid(!/[/\\]/.test(key) && key !== "." && key !== "..");
  return key;
}

function totals<const K extends string>(value: unknown, fields: readonly K[]) {
  if (value === undefined) return;
  requireValid(record(value));
  // Only the specified counters can enter the cache, never an owner response.
  const result = {} as Record<K, number>;
  for (const key of fields) {
    const count = value[key];
    requireValid(typeof count === "number" && Number.isSafeInteger(count) && count >= 0);
    result[key] = count;
  }
  return result;
}

function projectDefaults(projects: unknown, withProjects: boolean) {
  if (projects == null) return null;
  requireValid(withProjects && record(projects));
  return {
    revision: label(projects["revision"]),
    default_id: projects["default_id"] === null ? null : label(projects["default_id"]),
  };
}

// Project only the public fields into the runtime cache, never raw provider or owner responses.
function decode(value: unknown, withProjects: boolean): StorageSettings {
  requireValid(record(value));
  const { locations, policies, projects, suggestion, roots, can_add_s3 } = value;
  requireValid(
    Array.isArray(locations) && Array.isArray(policies) && Array.isArray(roots) && typeof can_add_s3 === "boolean",
  );
  requireValid(suggestion == null || record(suggestion));
  return {
    suggestion: suggestion == null ? null : { id: label(suggestion["id"]), revision: label(suggestion["revision"]) },
    projects: projectDefaults(projects, withProjects),
    transfers: totals(value["transfers"], ["pending", "switched", "readers"]),
    project_moves: totals(value["project_moves"], ["waiting", "admitted", "blocked", "incomplete", "switched"]),
    locations: locations.map(destination),
    policies: policies.map(policy),
    roots: roots.map(root),
    can_add_s3,
  };
}

const path = "storage/admin";

export function storageResource(withProjects: boolean): Resource<StorageSettings> {
  return {
    owner: withProjects ? { id: "projects" } : host,
    key: ["storage", "admin"],
    reportRefreshing: true,
    async read({ request, session }) {
      if (session.access.role !== "admin") throw new SettingsReadError(403);
      const response = await request(path, { redirect: "error" });
      if (response.status !== 200) throw new SettingsReadError(response.status);
      return decode(await json(response), withProjects);
    },
  };
}

export async function save(runtime: BrowserRuntime, resource: Resource<StorageSettings>, change: Change) {
  const input = { body: JSON.stringify(change) };
  try {
    return await runtime.mutate(
      {
        owner: resource.owner,
        record: () => resource.key,
        async write({ body }, { request }) {
          const response = await request(path, {
            method: "PUT",
            body,
            redirect: "error",
            headers: { "Content-Type": "application/json" },
          });
          return response.status;
        },
        effects(status, _, cache) {
          if (status !== 204) return;
          cache.invalidate(resource.key);
          if (resource.owner.id === "projects") cache.invalidate(["storage", "destinations"], ["storage", "settings"]);
        },
      },
      input,
    );
  } finally {
    // Query Core retains completed mutation inputs, including refused credentials.
    input.body = "";
  }
}
