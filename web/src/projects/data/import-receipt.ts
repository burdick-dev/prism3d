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

/** An explicit retry of today's listing import, never a fallback from reviewed intake. */
export async function recoverImport(project: ProjectImport, scope?: string) {
  try {
    const receipt = await lookup(project.import_id, scope);
    if (!receipt) return await saveProject(project, scope);
    const reply = await receipt.json();
    if (isProject(reply) && reply.source_url === project.source_url && reply.file_name === project.source.file.name) {
      return presentProject(reply);
    }
  } catch {
    // Even a definite rejection on replay cannot disprove the original commit.
  }
  throw new Error(uncertain);
}

type ExpectedEntry = { id: string; member?: string };
type GroupAttempt = {
  import_id: string;
  destination: { type: "new" } | { type: "existing"; project_id: string };
  entries: readonly ExpectedEntry[];
};
type SavedEntry = ExpectedEntry & { file_id: string; revision_id: string; bundle_sha256?: string };
type GroupReceipt = { project_id: string; entries: SavedEntry[] };

function matches(entry: SavedEntry, expected: ExpectedEntry) {
  if (entry?.id !== expected.id || entry.member !== expected.member) return false;
  if (!isNonEmptyString(entry.file_id) || !isNonEmptyString(entry.revision_id)) return false;
  if (!expected.member) return entry.bundle_sha256 === undefined;
  return typeof entry.bundle_sha256 === "string" && /^[a-f0-9]{64}$/.test(entry.bundle_sha256);
}

/** Read only. Even a confirmed miss is not permission to upload a reviewed group. */
export async function recoverGroup(attempt: GroupAttempt, scope: string): Promise<GroupReceipt | null> {
  if (!scope || !attempt.entries.length) throw new Error(uncertain);
  const response = await lookup(attempt.import_id, scope);
  if (!response) return null;
  const result: GroupReceipt = await response.json();
  const { destination, entries } = attempt;
  if (!isNonEmptyString(result?.project_id)) throw new Error(uncertain);
  if (destination.type === "existing" && destination.project_id !== result.project_id) throw new Error(uncertain);
  if (!Array.isArray(result.entries) || result.entries.length !== entries.length) throw new Error(uncertain);
  if (!result.entries.every((entry, index) => matches(entry, entries[index]))) throw new Error(uncertain);
  return result;
}
