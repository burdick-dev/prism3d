import type { Mutation, ReadValue, Resource } from "@prism3d/shared/runtime";
import { projectsOwner } from "../owner";
import { type FileKind, isRecord, isSnapshot, type Policy, type Snapshot, type Target } from "./policy";

interface Project {
  readonly id: string;
  readonly title: string;
  readonly can_move: boolean;
}

export interface Library {
  readonly projects: readonly Project[];
  readonly storage_configured: boolean;
}

function isProject(value: unknown): value is Project {
  if (!isRecord(value)) return false;
  const { id, title, can_move } = value;
  return typeof id === "string" && id.length > 0 && typeof title === "string" && typeof can_move === "boolean";
}

function isLibrary(value: unknown): value is Library {
  if (!isRecord(value)) return false;
  const { projects, storage_configured: configured } = value;
  return typeof configured === "boolean" && Array.isArray(projects) && projects.every(isProject);
}

class PolicyReadError extends Error {
  constructor(readonly status: number) {
    super(`Projects read failed (${status})`);
  }
}

async function json<T>(response: Response, valid: (value: unknown) => value is T): Promise<T> {
  if (response.status !== 200) throw new PolicyReadError(response.status);
  const value: unknown = await response.json();
  if (!valid(value)) throw new Error("Invalid Projects response.");
  return value;
}

export const library: Resource<Library> = {
  owner: projectsOwner,
  key: ["library"],
  read: async ({ request }) => json(await request("library"), isLibrary),
};

export function readableData<T>(value: ReadValue<T> | undefined) {
  if (value?.status === "ready") return value.data;
  if (value?.status !== "failed") return undefined;
  // A previous answer is no longer usable after an access refusal or removal.
  if (value.error instanceof PolicyReadError && [401, 403, 404].includes(value.error.status)) return undefined;
  return value.data;
}

export function writableProjects(value: ReadValue<Library> | undefined) {
  return readableData(value)?.projects.filter(({ can_move }) => can_move) ?? [];
}

const policyKey = (...parts: readonly string[]) => ["revision-policies", ...parts];

export function policyPath(target: Target) {
  if (target.scope === "workshop") return "revision-policies";
  const id = encodeURIComponent(target.id);
  return target.scope === "location" ? `revision-policies/locations/${id}` : `library/${id}/revision-policies`;
}

export function policies(target: Target): Resource<Snapshot> {
  return {
    owner: projectsOwner,
    key: target.scope === "workshop" ? policyKey("workshop") : policyKey(target.scope, target.id),
    read: async ({ request }) => json(await request(policyPath(target)), isSnapshot),
  };
}

interface Change {
  readonly target: Target;
  readonly revision: string;
  readonly kind: FileKind;
  readonly policy: Policy | null;
}

export type Outcome =
  | { readonly status: "saved"; readonly snapshot: Snapshot }
  | { readonly status: "stale" | "invalid" | "denied" | "unconfirmed" };

async function outcome(response: Response): Promise<Outcome> {
  if (response.status === 409) return { status: "stale" };
  if (response.status === 422) return { status: "invalid" };
  if ([401, 403, 404].includes(response.status)) return { status: "denied" };
  try {
    return { status: "saved", snapshot: await json(response, isSnapshot) };
  } catch {
    // A transport or incomplete response cannot confirm that the change was saved.
    return { status: "unconfirmed" };
  }
}

export const savePolicy: Mutation<Change, Outcome> = {
  owner: projectsOwner,
  record: ({ target }) => policies(target).key,
  write: async ({ target, ...change }, { request }) =>
    outcome(
      await request(policyPath(target), {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(change),
      }),
    ),
  effects(result, { target }, cache) {
    if (result.status !== "saved") return;
    cache.replace(policies(target), result.snapshot);
    if (target.scope === "project") return;
    // A project snapshot embeds ancestor rules and revisions without its location ID.
    cache.invalidate(policyKey("project"));
    if (target.scope === "workshop") cache.invalidate(policyKey("location"));
  },
};
