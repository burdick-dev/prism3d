import type { Mutation, Resource } from "@prism3d/shared/runtime";
import { LibraryReadError, type Project, projectApi, projectResource } from "../screen/library";
import { projectsOwner } from "../screen/owner";
import { relativePath } from "./directory-api";
import {
  count,
  nonempty,
  nullableText,
  object,
  oneOf,
  projectWrite,
  refreshFilesKeys,
  scanKey,
  text,
} from "./file-api";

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

function validBaseline(value: Record<string, unknown>) {
  const { kind, file_id, revision_id, revision_number } = value;
  if ([file_id, revision_id, revision_number].every((field) => field === null))
    return kind === "pending" || kind === "new";
  return kind !== "new" && nonempty(file_id) && nonempty(revision_id) && count(revision_number) && revision_number >= 1;
}

function validChange(value: unknown): value is ExternalChange {
  if (!object(value)) return false;
  const { kind, path, size, model_id } = value;
  return (
    oneOf(kind, kinds) &&
    relativePath(path) &&
    count(size) &&
    nullableText(model_id) &&
    validObservation(value) &&
    validBaseline(value)
  );
}

function validObservation({ kind, path, previous_path, sha256 }: Record<string, unknown>) {
  const pathChanged =
    kind === "renamed" ? previous_path !== path && relativePath(previous_path) : previous_path === null;
  const digest = sha256 === null ? kind === "pending" : text(sha256) && /^[a-f0-9]{64}$/i.test(sha256);
  return pathChanged && digest;
}

function validScan(value: unknown, project: Project): value is Scan {
  if (!object(value) || value["location_revision"] !== project.location_revision || !count(value["generation"]))
    return false;
  const { changes, capture } = value;
  if (!Array.isArray(changes) || !changes.every(validChange)) return false;
  if (new Set(changes.map(({ path }) => path)).size !== changes.length) return false;
  return validCapture(capture, changes);
}

function validCapture(capture: unknown, changes: readonly ExternalChange[]) {
  if (capture == null) return true;
  if (!object(capture) || !nonempty(capture["revision"]) || !Array.isArray(capture["paths"])) return false;
  const edits = new Set(changes.filter(({ kind }) => kind === "modified").map(({ path }) => path));
  return capture["paths"].every((path) => text(path) && edits.delete(path));
}

export function scanResource(project: Project, check: number, attempt: number): Resource<Scan | null> {
  return {
    owner: projectsOwner,
    key: [...scanKey(project.id), project.location_id, project.location_revision, check, attempt],
    staleTime: 0,
    async read(context) {
      const reply = await projectWrite(context, `${projectApi(project.id)}/external-changes/scan`, "POST", {});
      if (reply.status === 404) return null;
      if (reply.status !== 200) throw new LibraryReadError(reply.status);
      if (!validScan(reply.data, project)) throw new Error("Invalid scan.");
      return reply.data;
    },
  };
}

export function applyExternal(project: Project): Mutation<{ scan: Scan; review: Review }, void> {
  const id = project.id;
  return {
    owner: projectsOwner,
    record: () => projectResource(id).key,
    async write({ scan, review }, context) {
      const { generation, location_revision } = scan;
      const reply = await projectWrite(context, `${projectApi(id)}/external-changes/apply`, "POST", {
        generation,
        location_revision,
        ...review,
      });
      if (reply.status !== 200) throw new LibraryReadError(reply.status);
      const data = reply.data;
      if (!object(data) || !nonempty(data["file_id"]) || !nonempty(data["revision_id"])) {
        throw new Error("Invalid receipt.");
      }
      if (!matchesReview(review.change, data["file_id"], data["revision_id"]))
        throw new Error("Unexpected file or revision.");
    },
    effects(_, __, cache) {
      cache.invalidate(...refreshFilesKeys(id));
    },
  };
}

function matchesReview(change: ExternalChange, fileId: string, revisionId: string) {
  if (change.kind === "new") return true;
  const same = change.kind === "renamed" || change.kind === "missing";
  return change.file_id === fileId && same === (change.revision_id === revisionId);
}

const problems = new Map([
  [409, { code: "changed", message: "The working directory has changed. Scan again and review the latest changes." }],
  [422, { code: "rejected", message: "Projects rejected this change. Check the file and scan again." }],
  [503, { code: "offline", message: "Storage is offline. Scan again when it’s available." }],
]);

export function externalError(error: unknown, fallback: string) {
  if (error instanceof TypeError) {
    return { code: "unreachable", message: "Could not reach Projects. Check your connection and scan again." };
  }
  const known = error instanceof LibraryReadError ? problems.get(error.status) : undefined;
  return known ?? { code: "unconfirmed", message: fallback };
}
