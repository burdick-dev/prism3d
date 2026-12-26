import type { BrowserRuntime, Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import { projectsOwner } from "../owner";

const path = "storage/settings";
const kinds = ["bundled", "external", "managed", "filesystem"] as const;
const key = ["storage", "settings"] as const;

type Destination = { endpoint: string | null; bucket: string; region: string };
export type StorageLocation = {
  id: string;
  name: string;
  kind: (typeof kinds)[number];
  available: boolean;
  is_default: boolean;
  in_use: boolean;
  external: Destination | null;
  root: string | null;
};
export type StorageSettings = {
  revision: string;
  can_add_s3: boolean;
  roots: string[];
  locations: StorageLocation[];
};
export type Credentials = { access_key_id: string; secret_access_key: string };
export type StorageUpdate =
  | { action: "make_default" | "remove"; id: string }
  | { action: "rename"; id: string; name: string }
  | ({ action: "rotate"; id: string } & Credentials)
  | { action: "add_filesystem"; name: string; root: string }
  | ({ action: "add_s3"; name: string } & Destination & Credentials);

class StorageReadError extends Error {
  constructor(readonly status: number) {
    super("Could not read storage settings");
  }
}

export function accessDenied(error: Error) {
  return error instanceof StorageReadError && [401, 403].includes(error.status);
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

function isList<T>(value: unknown, valid: (item: unknown) => item is T): value is T[] {
  return Array.isArray(value) && value.every(valid);
}

function isString(value: unknown): value is string {
  return typeof value === "string";
}

function isOptionalString(value: unknown): value is string | null {
  return value === null || isString(value);
}

function isDestination(value: unknown): value is Destination {
  return (
    isRecord(value) && isOptionalString(value["endpoint"]) && isString(value["bucket"]) && isString(value["region"])
  );
}

function isLocation(value: unknown): value is StorageLocation {
  if (!isRecord(value)) return false;
  const { id, name, kind, available, is_default, in_use, external, root } = value;
  return (
    isString(id) &&
    isString(name) &&
    kinds.some((candidate) => candidate === kind) &&
    [available, is_default, in_use].every((flag) => typeof flag === "boolean") &&
    (external === null || isDestination(external)) &&
    isOptionalString(root)
  );
}

function isStorageSettings(value: unknown): value is StorageSettings {
  return (
    isRecord(value) &&
    isString(value["revision"]) &&
    typeof value["can_add_s3"] === "boolean" &&
    isList(value["roots"], isString) &&
    isList(value["locations"], isLocation)
  );
}

async function readSettings(response: Response): Promise<StorageSettings> {
  // An upstream error can contain request data. Never display its body.
  if (response.status !== 200) throw new StorageReadError(response.status);
  const data: unknown = await response.json();
  if (!isStorageSettings(data)) throw new Error("Unexpected project storage response");
  const { revision, can_add_s3, roots, locations } = data;
  return { revision, can_add_s3, roots, locations: locations.map(publicLocation) };
}

function publicLocation(location: StorageLocation): StorageLocation {
  const { id, name, kind, available, is_default, in_use, external, root } = location;
  return {
    id,
    name,
    kind,
    available,
    is_default,
    in_use,
    external: external ? { endpoint: external.endpoint, bucket: external.bucket, region: external.region } : null,
    root,
  };
}

async function read({ request }: RequestContext) {
  return readSettings(await request(path, { redirect: "error" }));
}

export const storageSettings: Resource<StorageSettings> = { owner: projectsOwner, key, read };

type StorageWrite = { body: string };
type SaveOutcome = { status: "saved"; data: StorageSettings } | { status: "conflict" | "invalid" };

const save: Mutation<StorageWrite, SaveOutcome> = {
  owner: projectsOwner,
  record: () => key,
  async write(input, { request }) {
    const response = await request(path, {
      method: "PUT",
      headers: { "Content-Type": "application/json" },
      body: input.body,
      redirect: "error",
    });
    if (response.status === 409) return { status: "conflict" };
    if (response.status === 422) return { status: "invalid" };
    return { status: "saved", data: await readSettings(response) };
  },
  effects(outcome, _, cache) {
    if (outcome.status !== "saved") return;
    cache.replace(storageSettings, outcome.data);
    cache.invalidate(["storage", "destinations"], ["storage", "admin"]);
  },
};

export async function saveStorage(runtime: BrowserRuntime, update: StorageUpdate, revision: string) {
  const input = { body: JSON.stringify({ ...update, revision }) };
  try {
    return await runtime.mutate(save, input);
  } finally {
    // Query Core can retain a completed mutation's input, including a refused connection probe.
    input.body = "";
  }
}

// Retry only notifies on a changed query result. A conflict requires explicit read completion
// even if the latest answer equals the cached answer, so run that GET through the same record scope.
const reload: Mutation<undefined, StorageSettings> = {
  owner: projectsOwner,
  record: () => key,
  write: (_, context) => read(context),
  effects: (data, _, cache) => cache.replace(storageSettings, data),
};

export async function reloadStorage(runtime: BrowserRuntime) {
  await runtime.mutate(reload, undefined);
}
