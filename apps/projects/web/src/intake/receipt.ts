import type { RequestContext } from "@prism3d/shared/runtime";
import { isNonEmptyString } from "../screen/library";
import { importScopeHeader } from "../screen/upload";

interface ExpectedEntry {
  readonly id: string;
  readonly member?: string;
  readonly startsModel?: boolean;
}

export interface GroupReceipt {
  readonly destination: { type: "new" } | { type: "existing"; project_id: string };
  readonly entries: readonly ExpectedEntry[];
}

export function object(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

function matches(value: unknown, expected: ExpectedEntry) {
  if (!object(value)) return false;
  const { id, member, file_id, revision_id, model_id, bundle_sha256 } = value;
  if (id !== expected.id || member !== expected.member) return false;
  if (!isNonEmptyString(file_id) || !isNonEmptyString(revision_id)) return false;
  if (expected.startsModel) return isNonEmptyString(model_id) && bundle_sha256 === undefined;
  if (expected.member === undefined) return bundle_sha256 === undefined;
  return typeof bundle_sha256 === "string" && /^[a-f0-9]{64}$/.test(bundle_sha256);
}

export function groupProjectId(value: unknown, { destination, entries }: GroupReceipt): string | undefined {
  if (!object(value)) return;
  const { project_id, entries: received } = value;
  if (typeof project_id !== "string" || !project_id) return;
  if (destination.type === "existing" && destination.project_id !== project_id) return;
  if (!Array.isArray(received) || received.length !== entries.length) return;
  return entries.every((entry, index) => matches(received[index], entry)) ? project_id : undefined;
}

export function receipt(context: RequestContext, id: string, scope: string) {
  return context.request(`library/receipts/${encodeURIComponent(id)}`, {
    headers: { [importScopeHeader]: scope },
    signal: AbortSignal.timeout(30_000),
  });
}

/** A plain 404 may mean lost access or an older service, not a confirmed miss. */
export function confirmedMiss(response: Response, scope: string) {
  return Boolean(scope) && response.status === 404 && response.headers.get(importScopeHeader) === scope;
}
