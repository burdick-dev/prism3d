import { useQuery } from "@tanstack/react-query";
import type { Derivation, ProjectFile, ProjectModel, RevisionRights } from "../data/file-api";
import { isNonEmptyString, LibraryReadError, projectApi, read } from "../data/library-api";
import { directoryPost } from "../data/working-directory";

export type Summary = {
  id: string;
  name: string;
  description: string | null;
  created_by: string;
  created_at: string;
  generation: number;
  release: boolean;
  file_count: number;
};

export type Entry = Pick<ProjectFile, "id" | "kind" | "model_id" | "file_name"> &
  RevisionRights & {
    revision_id: string;
    revision_number: number;
    size: number | null;
    sha256: string | null;
    origin: string;
    parent_revision_id: string | null;
    derivation: Derivation | null;
  };

type ActionState = "allowed" | "restricted" | "unknown" | "unreviewed";

export type Detail = Summary & {
  project_id: string;
  title: string;
  source_url: string | null;
  creator: string | null;
  license: string | null;
  models: ProjectModel[];
  files: Entry[];
  dependencies: Entry[];
  zip_export?: ActionState;
  restore?: ActionState;
};

export const collection = (projectId: string) => `${projectApi(projectId)}/snapshots`;
export const snapshotPath = (projectId: string, id: string) => `${collection(projectId)}/${encodeURIComponent(id)}`;

function validSummary(item: Summary) {
  if (![item?.id, item?.name, item?.created_by].every(isNonEmptyString)) return false;
  const numbers = [item.generation, item.file_count, Date.parse(item.created_at)];
  return numbers.every(Number.isSafeInteger) && typeof item.release === "boolean";
}

export async function getSnapshots(projectId: string, signal: AbortSignal) {
  const list = await read<{ snapshots: Summary[] }>(collection(projectId), signal);
  if (!list.snapshots.every(validSummary)) throw new Error();
  return list;
}

export function useSnapshots(projectId: string) {
  return useQuery({
    queryKey: ["snapshots", projectId],
    queryFn: ({ signal }) => getSnapshots(projectId, signal),
    gcTime: 0,
  });
}

export async function getSnapshot(projectId: string, id: string, signal: AbortSignal) {
  const snapshot = await read<Detail>(snapshotPath(projectId, id), signal);
  if (![snapshot.project_id, snapshot.id].every(isNonEmptyString)) throw new Error();
  if (snapshot.project_id !== projectId || snapshot.id !== id) throw new LibraryReadError(404);
  return snapshot;
}

export function useSnapshot(projectId: string, id: string) {
  return useQuery({
    queryKey: ["snapshots", projectId, id],
    queryFn: ({ signal }) => getSnapshot(projectId, id, signal),
    gcTime: 0,
  });
}

export type Capture = Pick<Summary, "name" | "description" | "release" | "generation">;
export type Restore = { title: string; location_revision: string };

export class Rejection extends Error {
  constructor(readonly status: number) {
    super(rejections.get(status));
  }
}

const rejections = new Map([
  [404, "This project or snapshot is unavailable."],
  [
    409,
    "The project changed or this request conflicts with an earlier save. Reload and check before submitting again.",
  ],
  [422, "Check your entries and try again."],
]);

async function write(path: string, body: object, method = "POST") {
  const response = await fetch(path, { ...directoryPost(body), method });
  if (rejections.has(response.status)) throw new Rejection(response.status);
  const expected = method === "POST" ? [200, 201] : [200];
  if (!expected.includes(response.status)) throw new Error();
  return response.json();
}

function confirmsCapture(result: Summary, body: Capture) {
  // Another writer may have promoted it between the original request and a replay.
  const releaseMatches = !body.release || result.release;
  return result.name === body.name && result.generation === body.generation && releaseMatches;
}

export async function create(path: string, body: Capture): Promise<Summary> {
  const result = await write(path, body);
  if (!validSummary(result) || !confirmsCapture(result, body)) throw new Error();
  return result;
}

export async function restore(path: string, body: Restore, source: string): Promise<string> {
  const result = await write(path, body);
  if (!isNonEmptyString(result?.project_id) || result.project_id === source) throw new Error();
  return result.project_id;
}

export async function markRelease(snapshot: Detail): Promise<Summary> {
  const path = snapshotPath(snapshot.project_id, snapshot.id);
  const result = await write(`${path}/release`, {}, "PUT");
  if (!validSummary(result) || result.id !== snapshot.id || !result.release) throw new Error();
  return result;
}
