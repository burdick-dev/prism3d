import { isNonEmptyString, LibraryReadError, type Project, projectApi } from "./library-api";
import { directoryPost, relativePath } from "./working-directory";

const kinds = ["modified", "new", "renamed", "missing", "conflict", "pending"] as const;

export type ExternalChange = {
  kind: (typeof kinds)[number];
  path: string;
  previous_path: string | null;
  file_id: string | null;
  revision_id: string | null;
  revision_number: number | null;
  size: number;
  sha256: string | null;
  model_id: string | null;
};

export type Scan = {
  generation: number;
  location_revision: string;
  changes: ExternalChange[];
  capture?: { revision: string; paths: string[] } | null;
};

export type Review = { change: ExternalChange; model_id?: string | null; automatic?: string };

function count(value: number | null, minimum = 0) {
  return value !== null && Number.isSafeInteger(value) && value >= minimum;
}

function validBaseline({ kind, file_id, revision_id, revision_number }: ExternalChange) {
  const baseline = [file_id, revision_id, revision_number];
  if (baseline.every((value) => value === null)) return ["pending", "new"].includes(kind);
  if (kind === "new") return false;
  return [file_id, revision_id].every(isNonEmptyString) && count(revision_number, 1);
}

function validDigest({ kind, sha256 }: ExternalChange) {
  if (sha256 === null) return kind === "pending";
  return typeof sha256 === "string" && /^[a-f0-9]{64}$/i.test(sha256);
}

function validPaths({ kind, path, previous_path }: ExternalChange) {
  if (!relativePath(path)) return false;
  if (kind !== "renamed") return previous_path === null;
  return previous_path !== path && relativePath(previous_path);
}

function validChange(change: ExternalChange) {
  if (!kinds.includes(change?.kind)) return false;
  if (change.model_id !== null && !isNonEmptyString(change.model_id)) return false;
  return [count(change.size), validPaths(change), validBaseline(change), validDigest(change)].every(Boolean);
}

function validScan(reply: Scan, project: Project) {
  if (reply?.location_revision !== project.location_revision) return false;
  return count(reply.generation) && validList(reply.changes) && validCapture(reply);
}

function validCapture({ changes, capture }: Scan) {
  if (capture == null) return true;
  if (!isNonEmptyString(capture.revision) || !Array.isArray(capture.paths)) return false;
  const edits = new Set(changes.filter(({ kind }) => kind === "modified").map(({ path }) => path));
  return capture.paths.every((path) => edits.delete(path));
}

function validList(changes: ExternalChange[]) {
  if (!Array.isArray(changes) || !changes.every(validChange)) return false;
  return new Set(changes.map(({ path }) => path)).size === changes.length;
}

async function request(id: string, action: "scan" | "apply", body: object) {
  const url = `${projectApi(id)}/external-changes/${action}`;
  const response = await fetch(url, directoryPost(body));
  if (action === "scan" && response.status === 404) return undefined;
  if (response.status !== 200) throw new LibraryReadError(response.status);
  return response.json();
}

export async function scanDirectory(project: Project): Promise<Scan | null> {
  const scan = await request(project.id, "scan", {});
  if (scan === undefined) return null;
  if (!validScan(scan, project)) throw new Error("Invalid scan.");
  return scan;
}

export async function applyChange(id: string, { generation, location_revision }: Scan, review: Review) {
  const reply = await request(id, "apply", { generation, location_revision, ...review });
  if (![reply?.file_id, reply?.revision_id].every(isNonEmptyString)) throw new Error("Invalid receipt.");
  if (!matchesReview(review.change, reply)) throw new Error("Unexpected file or revision.");
}

function matchesReview(change: ExternalChange, reply: { file_id: string; revision_id: string }) {
  if (change.kind === "new") return true;
  if (change.file_id !== reply.file_id) return false;
  const sameRevision = ["renamed", "missing"].includes(change.kind);
  return sameRevision === (change.revision_id === reply.revision_id);
}

const problems = new Map([
  [409, { code: "changed", message: "The working directory has changed. Scan again and review the latest changes." }],
  [422, { code: "rejected", message: "Projects rejected this change. Check the file and scan again." }],
  [503, { code: "offline", message: "Storage is offline. Scan again when it’s available." }],
]);

/** What a failed scan or save stands for, and the words for it; `fallback` when it could not be confirmed. */
export function externalError(error: Error, fallback: string) {
  if (error instanceof TypeError) {
    return { code: "unreachable", message: "Could not reach Projects. Check your connection and scan again." };
  }
  const known = error instanceof LibraryReadError ? problems.get(error.status) : undefined;
  return known ?? { code: "unconfirmed", message: fallback };
}
