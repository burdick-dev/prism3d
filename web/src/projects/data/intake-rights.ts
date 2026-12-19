import type { Claims, FileRevision, Permissions, ProjectHistory } from "./file-api";
import { revisionProblem } from "./import-file";
import type { previewIntake } from "./intake";
import { webUrl } from "./web-url";

type Group = NonNullable<ReturnType<typeof previewIntake>["plan"]> & { location_id: string };
type Evidence = { granted_by: string; reference: string };
type Declaration = Pick<Permissions, "uses" | "basis"> & { evidence?: Evidence };
type Credit = Partial<Record<keyof Claims, string>>;

export type EntryReview = { attribution?: Credit; permission?: Declaration };

function text(value: string) {
  return value.trim().length > 0 && !value.includes("\0") && new TextEncoder().encode(value).length <= 4096;
}

function address(value?: string) {
  if (value === undefined) return true;
  if (/[\s\\\p{Cc}]/u.test(value)) return false;
  return /^https?:\/\/[^@/?#]+(?:[/?#]|$)/i.test(value) && webUrl(value) !== null;
}

function validCredit(credit: Credit = {}) {
  return Object.values(credit).every(text) && address(credit.source_url) && address(credit.license_url);
}

function documented({ basis, evidence }: Declaration) {
  if (evidence) return text(evidence.granted_by) && text(evidence.reference);
  return basis === "own_design";
}

function supportsStorage(declaration: Declaration) {
  const { uses } = declaration;
  return uses.managed_storage === "allowed" && uses.editable_copy === "allowed" && documented(declaration);
}

/** Pure pre-transfer check for one reviewed private destination. No file, preview
 * or evidence is sent anywhere. Discard reviews when the selection changes. */
export function reviewStorage(group: Group | null, reviews: ReadonlyMap<string, EntryReview>) {
  const blocked: string[] = [];
  if (!group?.location_id) return { blocked, plan: null };
  const entries = group.entries.map((entry) => {
    const { attribution, permission } = reviews.get(entry.id) ?? {};
    if (!permission || !supportsStorage(permission) || !validCredit(attribution)) blocked.push(entry.id);
    return { ...entry, attribution, permission };
  });
  const plan = blocked.length ? null : { ...group, entries, storage_basis: "reviewed" as const };
  return { blocked, plan };
}

function sources(history: ProjectHistory, ids: string[]) {
  const byId = new Map(history.files.flatMap((file) => file.revisions.map((rev) => [rev.id, rev] as const)));
  const revisions: FileRevision[] = [];
  const pending = new Set(ids);
  for (const id of pending) {
    const revision = byId.get(id);
    if (!revision) return null;
    revisions.push(revision);
    if (revision.parent_revision_id) pending.add(revision.parent_revision_id);
    revision.derivation?.revision_ids.forEach((input) => {
      pending.add(input);
    });
  }
  return revisions;
}

function canRemix({ permissions }: FileRevision) {
  return permissions?.in_scope === true && permissions.uses.remix === "allowed";
}

function remixProblem(revisions: FileRevision[]) {
  if (!revisions.some((rev) => rev.permissions)) return;
  const blocked = revisions.find((rev) => !canRemix(rev));
  if (blocked) return `Check remix permission for ${blocked.file_name} before uploading.`;
}

/** Follow the same exact parents and inputs as the service, before sending any file. */
export function selectionProblem(
  { history, ids }: { history?: ProjectHistory; ids: string[] },
  parent?: FileRevision,
  file?: File,
) {
  const selected = parent ? [parent.id, ...ids] : ids;
  if (file) {
    const problem = revisionProblem(file, parent?.file_name);
    if (problem) return problem;
  }
  return checkSources(history, selected);
}

function checkSources(history: ProjectHistory | undefined, ids: string[]) {
  if (!ids.length) return;
  const revisions = history && sources(history, ids);
  if (!revisions) return "Reload the project to check remix permission.";
  return remixProblem(revisions);
}
