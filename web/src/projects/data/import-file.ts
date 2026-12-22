import type { FileRevision, ProjectHistory } from "./file-api";
import { webUrl } from "./web-url";

/** Why a form cannot be sent: a code for the screen's state and the words it shows. */
export type Problem = { code: string; message: string };

export function listingProblem(value: string): Problem | undefined {
  if (!value) return;
  if (!webUrl(value)) {
    return { code: "listing_invalid", message: "Enter an HTTP or HTTPS listing URL without credentials." };
  }
  if (new TextEncoder().encode(value).length > 4096) {
    return { code: "listing_too_long", message: "Use a shorter listing URL (up to 4,096 bytes)." };
  }
  return undefined;
}

export function extension(name: string) {
  const dot = name.lastIndexOf(".");
  return dot < 0 ? "" : name.slice(dot).toLowerCase();
}

export function revisionProblem(file: Pick<File, "name" | "size">, parent?: string): Problem | null {
  if (!file.size) return { code: "empty", message: "This file is empty. Choose a nonempty file." };
  if (!parent) return null;
  const expected = extension(parent);
  if (extension(file.name) === expected) return null;
  const message = expected ? `Choose a ${expected} file for this revision.` : "Choose a file without an extension.";
  return { code: "extension", message };
}

export function sourceProblem(
  { history, ids }: { history?: ProjectHistory | undefined; ids: string[] },
  parentId?: string,
): Problem | undefined {
  const sources = parentId ? [parentId, ...ids] : ids;
  if (missingSources(history, sources)) {
    return { code: "sources_missing", message: "Reload the project to check the selected revisions." };
  }
  return undefined;
}

function dependencies({ parent_revision_id, derivation }: FileRevision) {
  const inputs = derivation?.revision_ids ?? [];
  return parent_revision_id ? [parent_revision_id, ...inputs] : inputs;
}

/** A selected revision and its parents and inputs must be in the loaded project. */
export function missingSources(history: ProjectHistory | undefined, ids: string[]) {
  if (!ids.length) return false;
  if (!history) return true;
  const byId = new Map(history.files.flatMap((file) => file.revisions.map((rev) => [rev.id, rev] as const)));
  return incompleteHistory(byId, ids);
}

function incompleteHistory(byId: ReadonlyMap<string, FileRevision>, ids: string[]) {
  const pending = new Set(ids);
  for (const id of pending) {
    const revision = byId.get(id);
    if (!revision) return true;
    for (const input of dependencies(revision)) pending.add(input);
  }
  return false;
}

const fileProblems = {
  folder: "Drop a single .3mf file, not a folder.",
  no_file: "Drop the downloaded file, not a link or image from the listing.",
  several: "Choose one 3MF file at a time.",
  empty: "This file is empty. Wait for the download to finish and try again.",
  unfinished: "Wait for the download to finish, then choose the .3mf file.",
  not_3mf: "Choose a .3mf file from your device.",
};
/** Why a chosen file cannot be imported: a code for the screen's state and the words it shows. */
export type FileProblem = Problem & { code: keyof typeof fileProblems };

export function fileProblem(files: ArrayLike<Pick<File, "name" | "size">>, hasFolder: boolean): FileProblem | null {
  const code = fileProblemCode(files, hasFolder);
  return code && { code, message: fileProblems[code] };
}

function fileProblemCode(files: ArrayLike<Pick<File, "name" | "size">>, hasFolder: boolean) {
  if (hasFolder) return "folder";
  const file = files[0];
  if (!file) return "no_file";
  if (files.length !== 1) return "several";
  const { name, size } = file;
  if (!size) return "empty";
  return downloadNameProblem(name);
}

function downloadNameProblem(name: string) {
  const suffix = extension(name);
  if ([".part", ".crdownload", ".download"].includes(suffix)) return "unfinished";
  if (suffix !== ".3mf" || !name.slice(0, -suffix.length).trim()) return "not_3mf";
  return null;
}
