import { isNonEmptyString, isProject, libraryApi, type ProjectImport, saveProject } from "./library-api";
import { presentProject } from "./project-presentation";
import { importScopeHeader } from "./upload";

const uncertain = "Could not confirm the earlier import. Retry or check Library before starting over.";

async function lookup(id: string, scope?: string) {
  const response = await fetch(`${libraryApi}/receipts/${encodeURIComponent(id)}`, {
    headers: scope ? { [importScopeHeader]: scope } : {},
    cache: "no-store",
    signal: AbortSignal.timeout(30_000),
  });
  // A plain 404 can also mean lost access or an older service without receipts.
  if (response.status === 404 && scope && response.headers.get(importScopeHeader) === scope) return null;
  if (response.status !== 200) throw new Error(uncertain);
  return response;
}

async function projectReceipt(project: ProjectImport, scope?: string) {
  try {
    const receipt = await lookup(project.import_id, scope);
    if (!receipt) return null;
    const reply = await receipt.json();
    if (isProject(reply) && reply.source_url === project.source_url && reply.file_name === project.source.file.name) {
      return presentProject(reply);
    }
  } catch {
    // A failed lookup is not a confirmed miss.
  }
  throw new Error(uncertain);
}

/** An explicit retry of today's listing import, never a fallback from reviewed intake. */
export async function recoverImport(project: ProjectImport, scope?: string) {
  const saved = await projectReceipt(project, scope);
  if (saved) return saved;
  return saveProject(project, scope).catch((error: Error) => {
    // Show why this resend failed, but don't release the pinned attempt:
    // the original request could have committed after the receipt lookup.
    throw new Error(`${error.message} ${uncertain}`);
  });
}

type ExpectedEntry = { id: string; member?: string; startsModel?: boolean };
export type GroupAttempt = {
  import_id: string;
  destination: { type: "new" } | { type: "existing"; project_id: string };
  entries: readonly ExpectedEntry[];
};
type SavedEntry = ExpectedEntry & { file_id: string; revision_id: string; model_id?: string; bundle_sha256?: string };
type GroupReceipt = { project_id: string; entries: SavedEntry[] };

function matches(entry: SavedEntry | undefined, expected: ExpectedEntry) {
  if (entry?.id !== expected.id || entry.member !== expected.member) return false;
  if (!isNonEmptyString(entry.file_id) || !isNonEmptyString(entry.revision_id)) return false;
  if (expected.startsModel) return isNonEmptyString(entry.model_id) && entry.bundle_sha256 === undefined;
  return matchesBundle(entry, expected);
}

function matchesBundle(entry: SavedEntry, expected: ExpectedEntry) {
  if (!expected.member) return entry.bundle_sha256 === undefined;
  return typeof entry.bundle_sha256 === "string" && /^[a-f0-9]{64}$/.test(entry.bundle_sha256);
}

function matchesDestination(result: GroupReceipt, destination: GroupAttempt["destination"]) {
  if (!isNonEmptyString(result?.project_id)) return false;
  return destination.type === "new" || destination.project_id === result.project_id;
}

function matchesEntries(saved: SavedEntry[], expected: readonly ExpectedEntry[]) {
  if (!Array.isArray(saved) || saved.length !== expected.length) return false;
  return expected.every((entry, index) => matches(saved[index], entry));
}

export async function groupReceipt(response: Response, attempt: GroupAttempt): Promise<GroupReceipt> {
  const result: GroupReceipt = await response.json();
  if (!matchesDestination(result, attempt.destination)) throw new Error(uncertain);
  if (!matchesEntries(result.entries, attempt.entries)) throw new Error(uncertain);
  return result;
}

/** Read only. Never start a group upload, even after a confirmed miss. */
export async function recoverGroup(attempt: GroupAttempt, scope: string): Promise<GroupReceipt | null> {
  if (!scope || !attempt.entries.length) throw new Error(uncertain);
  const response = await lookup(attempt.import_id, scope);
  return response ? groupReceipt(response, attempt) : null;
}
