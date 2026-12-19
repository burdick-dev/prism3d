import { errorMessage, isNonEmptyString, projectApi, read } from "./library-api";
import { saveTimeoutMs, upload } from "./upload";

export type ProjectModel = { id: string; name: string };
export type ProjectHistory = { generation?: number; models?: ProjectModel[]; files: ProjectFile[] };
export type Derivation = { revision_ids: string[]; tool: string | null; settings: string | null };

export type Claims = {
  creator?: string | null;
  profile_author?: string | null;
  license?: string | null;
  license_url?: string | null;
  source_url?: string | null;
};

type Use = "managed_storage" | "editable_copy" | "zip_export" | "remix" | "restore";
export type Permissions = {
  basis: "permission" | "own_design";
  uses: Partial<Record<Use, "allowed" | "restricted">>;
  in_scope?: boolean;
};
export type RevisionRights = {
  attribution?: {
    method: string;
    acquired_at: string;
    user: Claims;
    embedded: Claims & { profile_title?: string | null };
  };
  permissions?: Permissions | null;
};

export type FileRevision = RevisionRights & {
  id: string;
  parent_revision_id: string | null;
  derivation: Derivation | null;
  file_name: string;
  size: number | null;
  sha256: string | null;
  saved_at: string;
  session?: number | null;
  retention?: "kept" | "protected" | "outside";
  pinned?: boolean;
  automatic?: boolean;
} & (
    | { origin: "manual_import" | "local_upload" | "own_design" | "attributed_import" | "parent"; saved_by: string }
    | { origin: "external"; saved_by: null }
  );

export type ProjectFile = {
  id: string;
  model_id: string | null;
  file_name: string;
  kind: "source" | "exchange" | "mesh" | "print" | "sliced" | "document" | "image" | "other";
  revisions: FileRevision[];
};

export function getProjectFiles(id: string, signal: AbortSignal) {
  return read<ProjectHistory>(`${projectApi(id)}/files`, signal);
}

export async function pinRevision(id: string, revisionId: string, pinned: boolean) {
  const fallback = "Could not confirm the pin change. Try again.";
  const path = `${projectApi(id)}/revisions/${encodeURIComponent(revisionId)}/pin`;
  const reply = await writeProjectJson(path, "PUT", { pinned }, fallback);
  if (reply?.pinned !== pinned) throw new Error(fallback);
}

/** Input checkboxes and lineage links must identify the same revision, even for duplicate uploads. */
export function revisionChoices(history: ProjectHistory) {
  const models = new Map<string | null, string>(history.models?.map(({ id, name }) => [id, name]));
  const counts = new Map<string, number>();
  const choices = history.files.flatMap((file) => {
    const model = models.get(file.model_id) ?? "Project files";
    return file.revisions.map(({ id, file_name, derivation }, index) => {
      const label = `${model} · ${file_name}, revision ${index + 1}`;
      counts.set(label, (counts.get(label) ?? 0) + 1);
      return { fileId: file.id, id, label, derivation };
    });
  });
  for (const choice of choices) {
    if (counts.get(choice.label) !== 1) choice.label += ` · ${choice.id}`;
  }
  return choices;
}

export type FileSave = {
  id: string;
  save_id: string;
  file: File;
  source_url?: string;
  parent_revision_id?: string;
  model_id?: string;
  derivation?: Derivation;
};

export class FileRejected extends Error {}

function setFileTarget(body: FormData, { parent_revision_id, model_id }: FileSave) {
  if (parent_revision_id) body.set("parent_revision_id", parent_revision_id);
  else if (model_id) body.set("model_id", model_id);
}

function fileForm(save: FileSave) {
  const { save_id, file, source_url, derivation } = save;
  const body = new FormData();
  body.set("save_id", save_id);
  if (source_url) body.set("source_url", source_url);
  setFileTarget(body, save);
  if (derivation) body.set("derivation", JSON.stringify(derivation));
  body.set("file", file);
  return body;
}

export async function saveFile(save: FileSave) {
  const fallback = "Could not save the file. Try again.";
  const response = await upload(`${projectApi(save.id)}/files`, fileForm(save), fallback);
  const reply = await response.json().catch(() => null);
  if ([403, 422].includes(response.status)) throw new FileRejected(errorMessage(reply?.error, fallback));
  if (![200, 201].includes(response.status)) throw new Error(errorMessage(reply?.error, fallback));
  if (![reply?.file_id, reply?.revision_id].every(isNonEmptyString)) throw new Error(fallback);
}

export async function writeProjectJson(path: string, method: "POST" | "PUT", body: object, fallback: string) {
  const response = await fetch(path, {
    method,
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(saveTimeoutMs),
  }).catch(() => {
    throw new Error(fallback);
  });
  const reply = await response.json().catch(() => null);
  const expected = method === "POST" ? 201 : 200;
  if (response.status !== expected) throw new Error(errorMessage(reply?.error, fallback));
  return reply;
}

type InputRecord = { id: string; revisionId: string; derivation: Derivation };

function sameInputs(ids: unknown, expected: string[]) {
  if (!Array.isArray(ids) || ids.length !== expected.length) return false;
  return expected.every((id, index) => ids[index] === id);
}

export async function recordInputs({ id, revisionId, derivation }: InputRecord): Promise<Derivation> {
  const fallback = "Could not record inputs. Check the revision and try again.";
  const path = `${projectApi(id)}/revisions/${encodeURIComponent(revisionId)}/inputs`;
  const reply = await writeProjectJson(path, "PUT", derivation, fallback);
  if (!sameInputs(reply?.revision_ids, derivation.revision_ids)) throw new Error(fallback);
  const details = [reply.tool, reply.settings];
  if (!details.every((value) => value === null || typeof value === "string")) throw new Error(fallback);
  return reply;
}
