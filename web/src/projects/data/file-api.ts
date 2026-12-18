import { errorMessage, isNonEmptyString, projectApi, read } from "./library-api";
import { upload } from "./upload";

export type FileRevision = {
  id: string;
  parent_revision_id: string | null;
  file_name: string;
  size: number | null;
  sha256: string | null;
  saved_at: string;
  saved_by: string;
  origin: "manual_import" | "local_upload" | "parent";
};

export type ProjectFile = {
  id: string;
  file_name: string;
  kind: "source" | "exchange" | "mesh" | "print" | "sliced" | "document" | "image" | "other";
  revisions: FileRevision[];
};

export async function getProjectFiles(id: string, signal: AbortSignal) {
  const { files } = await read<{ files: ProjectFile[] }>(`${projectApi(id)}/files`, signal);
  return files;
}

export type FileSave = { id: string; save_id: string; file: File; parent_revision_id?: string };

function fileForm({ save_id, file, parent_revision_id }: FileSave) {
  const body = new FormData();
  body.set("save_id", save_id);
  if (parent_revision_id) body.set("parent_revision_id", parent_revision_id);
  body.set("file", file);
  return body;
}

export async function saveFile(save: FileSave) {
  const fallback = "Could not save the file. Try again.";
  const response = await upload(`${projectApi(save.id)}/files`, fileForm(save), fallback);
  const reply = await response.json().catch(() => null);
  if (![200, 201].includes(response.status)) throw new Error(errorMessage(reply?.error, fallback));
  if (!isNonEmptyString(reply?.file_id) || !isNonEmptyString(reply?.revision_id)) throw new Error(fallback);
}
