import type { RequestContext, Resource } from "@prism3d/shared/runtime";
import { libraryResource, projectApi, projectResource } from "../screen/library";
import { projectsOwner, readProjectJson } from "../screen/owner";
import { saveTimeoutMs } from "../screen/upload";

export type ProjectModel = { id: string; name: string };
export type ProjectHistory = { generation?: number | undefined; models?: ProjectModel[]; files: ProjectFile[] };
export type Derivation = { revision_ids: string[]; tool: string | null; settings: string | null };
export type Claims = {
  creator?: string | null;
  profile_author?: string | null;
  license?: string | null;
  license_url?: string | null;
  source_url?: string | null;
};
type CreditRecord = {
  method: string;
  acquired_at: string;
  user: Claims;
  embedded: Claims & { profile_title?: string | null };
};
export type Attribution = CreditRecord & { source_credits?: CreditRecord[] };

const uploadOrigins = [
  "manual_import",
  "local_upload",
  "own_design",
  "attributed_import",
  "parent",
  "revision",
] as const;
const kinds = ["source", "exchange", "mesh", "print", "sliced", "document", "image", "other"] as const;
const retention = ["kept", "protected", "outside"] as const;

export type FileRevision = {
  id: string;
  attribution?: Attribution;
  source_revision?: { project_id: string; revision_id: string };
  parent_revision_id: string | null;
  derivation: Derivation | null;
  file_name: string;
  size: number | null;
  sha256: string | null;
  saved_at: string;
  session?: number | null;
  retention?: (typeof retention)[number] | undefined;
  pinned?: boolean;
  automatic?: boolean;
} & ({ origin: (typeof uploadOrigins)[number]; saved_by: string } | { origin: "external"; saved_by: null });

export type ProjectFile = {
  id: string;
  model_id: string | null;
  file_name: string;
  kind: (typeof kinds)[number];
  revisions: FileRevision[];
};

export function object(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

export function text(value: unknown): value is string {
  return typeof value === "string";
}

export function nullableText(value: unknown): value is string | null {
  return value === null || text(value);
}

export function count(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
}

export function nonempty(value: unknown): value is string {
  return text(value) && value.length > 0;
}

export function listOf(value: unknown, check: (value: unknown) => boolean) {
  return Array.isArray(value) && value.every(check);
}

export function optional(value: unknown, check: (value: unknown) => boolean) {
  return value === undefined || check(value);
}

export function oneOf<T>(value: unknown, choices: readonly T[]): value is T {
  return choices.some((choice) => choice === value);
}

export function fileKind(value: unknown): value is ProjectFile["kind"] {
  return oneOf(value, kinds);
}

function claims(value: unknown) {
  return (
    object(value) &&
    ["creator", "profile_author", "license", "license_url", "source_url", "profile_title"].every(
      (key) => value[key] === undefined || nullableText(value[key]),
    )
  );
}

function credit(value: unknown): value is CreditRecord {
  return (
    object(value) &&
    text(value["method"]) &&
    text(value["acquired_at"]) &&
    claims(value["user"]) &&
    claims(value["embedded"])
  );
}

export function attribution(value: unknown): value is Attribution {
  if (!object(value)) return false;
  const sources = value["source_credits"];
  return credit(value) && (sources === undefined || (Array.isArray(sources) && sources.every(credit)));
}

export function derivation(value: unknown): value is Derivation {
  return (
    object(value) &&
    Array.isArray(value["revision_ids"]) &&
    value["revision_ids"].every(text) &&
    nullableText(value["tool"]) &&
    nullableText(value["settings"])
  );
}

export function model(value: unknown): value is ProjectModel {
  return object(value) && text(value["id"]) && Boolean(value["id"]) && text(value["name"]);
}

function revisionFacts(value: Record<string, unknown>) {
  const { id, file_name, saved_at, parent_revision_id, size, sha256 } = value;
  return (
    text(id) &&
    text(file_name) &&
    text(saved_at) &&
    Number.isFinite(Date.parse(saved_at)) &&
    nullableText(parent_revision_id) &&
    (size === null || count(size)) &&
    nullableText(sha256)
  );
}

function revisionProvenance(value: Record<string, unknown>) {
  const source = value["source_revision"];
  return (
    (value["derivation"] === null || derivation(value["derivation"])) &&
    optional(value["attribution"], attribution) &&
    optional(source, (record) => object(record) && text(record["project_id"]) && text(record["revision_id"]))
  );
}

function revisionPolicy(value: Record<string, unknown>) {
  const { session, pinned, automatic } = value;
  return (
    (session == null || count(session)) &&
    optional(value["retention"], (entry) => oneOf(entry, retention)) &&
    [pinned, automatic].every((flag) => optional(flag, (entry) => typeof entry === "boolean"))
  );
}

function revision(value: unknown): value is FileRevision {
  if (!object(value)) return false;
  const origin = value["origin"];
  const author =
    origin === "external" ? value["saved_by"] === null : oneOf(origin, uploadOrigins) && text(value["saved_by"]);
  return author && revisionFacts(value) && revisionProvenance(value) && revisionPolicy(value);
}

function file(value: unknown): value is ProjectFile {
  return (
    object(value) &&
    text(value["id"]) &&
    text(value["file_name"]) &&
    nullableText(value["model_id"]) &&
    fileKind(value["kind"]) &&
    Array.isArray(value["revisions"]) &&
    value["revisions"].length > 0 &&
    value["revisions"].every(revision)
  );
}

function history(value: unknown): value is ProjectHistory {
  return (
    object(value) &&
    (value["generation"] === undefined || count(value["generation"])) &&
    (value["models"] === undefined || (Array.isArray(value["models"]) && value["models"].every(model))) &&
    Array.isArray(value["files"]) &&
    value["files"].every(file)
  );
}

export const filesKey = (id?: string) => (id === undefined ? ["project-files"] : ["project-files", id]);
export const directoryKey = (id: string) => ["working-directory", id];
export const scanKey = (id: string) => ["external-changes", id];

export function filesResource(id: string): Resource<ProjectHistory> {
  return {
    owner: projectsOwner,
    key: filesKey(id),
    staleTime: 0,
    async read(context) {
      const reply = await readProjectJson<unknown>(context, `${projectApi(id)}/files`);
      if (!history(reply)) throw new Error("Invalid project history.");
      return reply;
    },
  };
}

export function refreshFilesKeys(id: string) {
  return [filesKey(id), projectResource(id).key, libraryResource().key, directoryKey(id)];
}

export function revisionPath(project: string, revision: string) {
  return `${projectApi(project)}/revisions/${encodeURIComponent(revision)}`;
}

export async function projectWrite(context: RequestContext, path: string, method: "POST" | "PUT", body: object) {
  const response = await context.request(path, {
    method,
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    redirect: "error",
    signal: AbortSignal.timeout(saveTimeoutMs),
  });
  const data: unknown = await response.json().catch(() => undefined);
  return { status: response.status, data };
}

/** Input checkboxes and lineage links distinguish duplicate uploads by their exact revision IDs. */
export function revisionChoices(history: ProjectHistory) {
  const models = new Map<string | null, string>(history.models?.map(({ id, name }) => [id, name]));
  const counts = new Map<string, number>();
  const choices = history.files.flatMap((file) => {
    const group = models.get(file.model_id) ?? "Project files";
    return file.revisions.map(({ id, file_name, derivation }, index) => {
      const label = `${group} · ${file_name}, revision ${index + 1}`;
      counts.set(label, (counts.get(label) ?? 0) + 1);
      return { fileId: file.id, id, label, derivation };
    });
  });
  for (const choice of choices) {
    if (counts.get(choice.label) !== 1) choice.label += ` · ${choice.id}`;
  }
  return choices;
}
