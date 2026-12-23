import type { FileRevision, ProjectHistory } from "../project-files/file-api";
import { webUrl } from "../screen/web-url";

export interface Problem {
  readonly code: string;
  readonly message: string;
}

/** A locally refused selection; its code stays distinct from a service failure. */
export class SelectionProblem extends Error {
  constructor(
    message: string,
    readonly code: string,
  ) {
    super(message);
  }
}

export function listingProblem(value: string): Problem | undefined {
  if (!value) return;
  if (!webUrl(value))
    return { code: "listing_invalid", message: "Enter an HTTP or HTTPS listing URL without credentials." };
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
  if (parent === undefined) return null;
  const expected = extension(parent);
  if (extension(file.name) === expected) return null;
  const message = expected ? `Choose a ${expected} file for this revision.` : "Choose a file without an extension.";
  return { code: "extension", message };
}

function dependencies({ parent_revision_id, derivation }: FileRevision) {
  const inputs = derivation?.revision_ids ?? [];
  return parent_revision_id ? [parent_revision_id, ...inputs] : inputs;
}

/** A selected revision and all edit parents and inputs must belong to the loaded history. */
export function missingSources(history: ProjectHistory | undefined, ids: readonly string[]) {
  if (!ids.length) return false;
  if (!history) return true;
  const revisions = new Map(history.files.flatMap((file) => file.revisions.map((rev) => [rev.id, rev] as const)));
  const pending = new Set(ids);
  for (const id of pending) {
    const revision = revisions.get(id);
    if (!revision) return true;
    for (const input of dependencies(revision)) pending.add(input);
  }
  return false;
}

export function single3mf(files: ArrayLike<Pick<File, "name" | "size">>): Problem | null {
  const file = files[0];
  if (!file) return { code: "no_file", message: "Choose the downloaded file, not a link." };
  if (files.length !== 1) return { code: "several", message: "Choose one 3MF file at a time." };
  if (!file.size)
    return { code: "empty", message: "This file is empty. Wait for the download to finish and try again." };
  const suffix = extension(file.name);
  if ([".part", ".partial", ".crdownload", ".download"].includes(suffix)) {
    return { code: "unfinished", message: "Wait for the download to finish, then choose the .3mf file." };
  }
  if (suffix !== ".3mf" || !file.name.slice(0, -suffix.length).trim()) {
    return { code: "not_3mf", message: "Choose a .3mf file from your device." };
  }
  return null;
}
