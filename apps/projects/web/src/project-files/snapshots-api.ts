import type { Mutation, Resource } from "@prism3d/shared/runtime";
import { LibraryReadError, libraryResource, projectApi, projectResource } from "../screen/library";
import { projectsOwner, readProjectJson } from "../screen/owner";
import {
  type Attribution,
  attribution,
  count,
  type Derivation,
  derivation,
  fileKind,
  filesKey,
  listOf,
  model,
  nonempty,
  nullableText,
  object,
  optional,
  type ProjectFile,
  type ProjectModel,
  projectWrite,
  text,
} from "./file-api";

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
export type Entry = Pick<ProjectFile, "id" | "kind" | "model_id" | "file_name"> & {
  attribution?: Attribution;
  revision_id: string;
  revision_number: number;
  size: number | null;
  sha256: string | null;
  origin: string;
  parent_revision_id: string | null;
  derivation: Derivation | null;
};
export type Detail = Summary & {
  project_id: string;
  title: string;
  source_url: string | null;
  creator: string | null;
  license: string | null;
  models: ProjectModel[];
  files: Entry[];
  dependencies: Entry[];
};

const collection = (id: string) => `${projectApi(id)}/snapshots`;
export const snapshotPath = (id: string, snapshot: string) => `${collection(id)}/${encodeURIComponent(snapshot)}`;

function summary(value: unknown): value is Summary {
  if (!object(value)) return false;
  const { id, name, description, created_by, created_at, generation, release, file_count } = value;
  return (
    [id, name, created_by].every(nonempty) &&
    nullableText(description) &&
    text(created_at) &&
    Number.isFinite(Date.parse(created_at)) &&
    count(generation) &&
    typeof release === "boolean" &&
    count(file_count)
  );
}

function entry(value: unknown): value is Entry {
  if (!object(value)) return false;
  const { id, kind, model_id, file_name, revision_id, revision_number, size, sha256, origin, parent_revision_id } =
    value;
  const source = value["derivation"];
  const credit = value["attribution"];
  return (
    [id, file_name, revision_id, origin].every(text) &&
    fileKind(kind) &&
    [model_id, sha256, parent_revision_id].every(nullableText) &&
    count(revision_number) &&
    (size === null || count(size)) &&
    entryProvenance(source, credit)
  );
}

function entryProvenance(source: unknown, credit: unknown) {
  return (source === null || derivation(source)) && optional(credit, attribution);
}

function detail(value: unknown): value is Detail {
  if (!object(value)) return false;
  const { project_id, title, source_url, creator, license, models, files, dependencies } = value;
  return (
    summary(value) &&
    text(project_id) &&
    text(title) &&
    [source_url, creator, license].every(nullableText) &&
    listOf(models, model) &&
    listOf(files, entry) &&
    listOf(dependencies, entry)
  );
}

export function snapshotsResource(id: string): Resource<{ snapshots: Summary[] }> {
  return {
    owner: projectsOwner,
    key: ["snapshots", id],
    staleTime: 0,
    async read(context) {
      const value = await readProjectJson<unknown>(context, collection(id));
      const snapshots = object(value) ? value["snapshots"] : undefined;
      if (!Array.isArray(snapshots) || !snapshots.every(summary)) throw new Error("Invalid snapshot list.");
      return { snapshots };
    },
  };
}

export function snapshotResource(id: string, snapshot: string): Resource<Detail> {
  return {
    owner: projectsOwner,
    key: ["snapshots", id, snapshot],
    staleTime: 0,
    async read(context) {
      const value = await readProjectJson<unknown>(context, snapshotPath(id, snapshot));
      if (!object(value) || !text(value["project_id"]) || !text(value["id"]))
        throw new Error("Invalid snapshot identity.");
      if (value["project_id"] !== id || value["id"] !== snapshot) throw new LibraryReadError(404);
      if (!detail(value)) throw new Error("Invalid snapshot details.");
      return value;
    },
  };
}

export type Capture = Pick<Summary, "name" | "description" | "release" | "generation"> & { request_id: string };
export type Restore = { title: string; location_revision: string; request_id: string };
export type Rejected = { kind: "rejected"; status: number };
export type Unconfirmed = { kind: "unconfirmed" };
export type Result<T> = Rejected | Unconfirmed | { kind: "saved"; result: T };

function result<T>(status: number | undefined, confirmed?: T): Result<T> {
  if (status === 404 || status === 409 || status === 422) return { kind: "rejected", status };
  return confirmed === undefined ? { kind: "unconfirmed" } : { kind: "saved", result: confirmed };
}

function saveSummary(item: Summary, current: readonly Summary[]) {
  return {
    snapshots: current.some((saved) => saved.id === item.id)
      ? current.map((saved) => (saved.id === item.id ? item : saved))
      : [item, ...current],
  };
}

export function captureSnapshot(id: string, current: () => readonly Summary[]): Mutation<Capture, Result<Summary>> {
  return {
    owner: projectsOwner,
    record: () => projectResource(id).key,
    async write(body, context) {
      const reply = await projectWrite(context, collection(id), "POST", body).catch(() => undefined);
      const data = reply?.data;
      const confirmed =
        (reply?.status === 200 || reply?.status === 201) &&
        summary(data) &&
        data.name === body.name &&
        data.generation === body.generation &&
        (!body.release || data.release);
      return result(reply?.status, confirmed ? data : undefined);
    },
    effects(outcome, _, cache) {
      if (outcome.kind !== "saved") return;
      cache.replace(snapshotsResource(id), saveSummary(outcome.result, current()));
      cache.invalidate(filesKey(id));
    },
  };
}

export function restoreSnapshot(id: string, snapshot: string): Mutation<Restore, Result<string>> {
  return {
    owner: projectsOwner,
    record: () => projectResource(id).key,
    async write(body, context) {
      const reply = await projectWrite(context, `${snapshotPath(id, snapshot)}/restore`, "POST", body).catch(
        () => undefined,
      );
      const data = reply?.data;
      const project = object(data) ? data["project_id"] : undefined;
      return result(
        reply?.status,
        (reply?.status === 200 || reply?.status === 201) && text(project) && project && project !== id
          ? project
          : undefined,
      );
    },
    effects(outcome, _, cache) {
      if (outcome.kind === "saved") cache.invalidate(libraryResource().key);
    },
  };
}

export function releaseSnapshot(snapshot: Detail, current: () => readonly Summary[]): Mutation<void, Result<Summary>> {
  const id = snapshot.project_id;
  return {
    owner: projectsOwner,
    record: () => projectResource(id).key,
    async write(_, context) {
      const reply = await projectWrite(context, `${snapshotPath(id, snapshot.id)}/release`, "PUT", {}).catch(
        () => undefined,
      );
      const data = reply?.data;
      return result(
        reply?.status,
        reply?.status === 200 && summary(data) && data.id === snapshot.id && data.release ? data : undefined,
      );
    },
    effects(outcome, _, cache) {
      if (outcome.kind !== "saved") return;
      cache.replace(snapshotsResource(id), saveSummary(outcome.result, current()));
      cache.replace(snapshotResource(id, snapshot.id), { ...snapshot, release: true });
    },
  };
}
