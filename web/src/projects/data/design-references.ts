import { projectAddress } from "../location";
import { type Detail, type Entry, getSnapshot, getSnapshots, type Summary } from "../snapshots/api";
import type { LibraryTarget } from "./designs";
import { type FileRevision, getProjectFiles, type ProjectHistory, revisionChoices } from "./file-api";
import { getProject, LibraryReadError, type Project } from "./library-api";
import { projectSize } from "./project-presentation";

export type ResolvedReference = { project: Project; label: string; selection: string; href: string };

async function checkedRead<T>(request: Promise<T>, signal: AbortSignal) {
  try {
    return await request;
  } catch (error) {
    signal.throwIfAborted();
    if (error instanceof LibraryReadError) throw error;
    throw new Error();
  }
}

export async function getSnapshotChoices(projectId: string, signal: AbortSignal): Promise<Summary[]> {
  const { snapshots } = await checkedRead(getSnapshots(projectId, signal), signal);
  return snapshots;
}

function nonblank(value: unknown) {
  return typeof value === "string" && value.trim().length > 0;
}

async function readProject(id: string, signal: AbortSignal) {
  const project = await getProject(id, signal);
  if (!nonblank(project.id)) throw new Error();
  if (project.id !== id) throw new LibraryReadError(404);
  if (!nonblank(project.title)) throw new Error();
  return project;
}

function exact<T extends { id: string }>(items: T[], id: string) {
  const matches = items.filter((item) => item.id === id);
  if (!matches.length) throw new LibraryReadError(404);
  if (matches.length !== 1) throw new Error();
  return matches[0];
}

async function readHistory(id: string, signal: AbortSignal) {
  const { models = [], files } = await getProjectFiles(id, signal);
  if (!Array.isArray(files)) throw new Error();
  if (!models.every((model) => nonblank(model.id) && nonblank(model.name))) throw new Error();
  return { models, files };
}

function validRevision({ id, file_name }: FileRevision) {
  return nonblank(id) && nonblank(file_name);
}

function revisionSize(size: number | null) {
  if (size != null && (!Number.isSafeInteger(size) || size < 0)) throw new Error();
  return projectSize(size);
}

function revisionSelection(history: ProjectHistory, id: string) {
  const revisions = history.files.flatMap((file) => file.revisions);
  if (!revisions.every(validRevision)) throw new Error();
  const { size } = exact(revisions, id);
  const { label } = exact(revisionChoices(history), id);
  return [label, revisionSize(size)].filter(Boolean).join(" · ");
}

function validEntry({ file_name, revision_number }: Entry) {
  return nonblank(file_name) && Number.isSafeInteger(revision_number) && revision_number > 0;
}

function snapshotSelection({ name, files, file_count }: Detail) {
  if (!nonblank(name) || files.length !== file_count || !files.every(validEntry)) throw new Error();
  return [name, capturedFiles(files)].filter(Boolean).join(" · ");
}

function capturedFiles(files: Entry[]) {
  const choices = files.slice(0, 3).map((file) => `${file.file_name}, revision ${file.revision_number}`);
  if (files.length > choices.length) choices.push(`+${files.length - choices.length} more`);
  return choices.join("; ");
}

export async function resolveReference(target: LibraryTarget, signal: AbortSignal): Promise<ResolvedReference> {
  return checkedRead(resolve(target, signal), signal);
}

async function resolve(target: LibraryTarget, signal: AbortSignal): Promise<ResolvedReference> {
  const project = await readProject(target.project_id, signal);
  const href = projectAddress(project.id);
  const { model_id, revision_id, snapshot_id } = target;
  if (model_id !== undefined) {
    const { models } = await readHistory(project.id, signal);
    const selection = exact(models, model_id).name;
    return { project, label: "Model", selection, href: `${href}#model-${encodeURIComponent(model_id)}` };
  }
  if (revision_id !== undefined) {
    const history = await readHistory(project.id, signal);
    const selection = revisionSelection(history, revision_id);
    return { project, label: "File revision", selection, href: `${href}#revision-${encodeURIComponent(revision_id)}` };
  }
  if (snapshot_id !== undefined) {
    const snapshot = await getSnapshot(project.id, snapshot_id, signal);
    const selection = snapshotSelection(snapshot);
    return { project, label: "Snapshot", selection, href: `${href}#snapshot-${encodeURIComponent(snapshot_id)}` };
  }
  return { project, label: "Project", selection: project.title, href };
}
