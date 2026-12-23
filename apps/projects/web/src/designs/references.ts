import type { RequestContext, Resource } from "@prism3d/shared/runtime";
import { type FileRevision, filesResource, type ProjectHistory, revisionChoices } from "../project-files/file-api";
import { type Detail, type Entry, snapshotResource, snapshotsResource } from "../project-files/snapshots-api";
import { LibraryReadError, projectResource } from "../screen/library";
import { projectAddress } from "../screen/navigation";
import { projectsOwner } from "../screen/owner";
import { projectSize } from "../screen/project-presentation";
import { nonempty } from "./decode";
import type { LibraryTarget } from "./model";

export const kinds = { project: "Project", model: "Model", revision: "File revision", snapshot: "Snapshot" } as const;
export type ReferenceKind = Exclude<keyof typeof kinds, "project">;

export interface ReferenceChoice {
  readonly id: string;
  readonly label: string;
}

export interface ResolvedReference {
  readonly title: string;
  readonly label: string;
  readonly selection: string;
  readonly href: string;
}

export function denied(error: unknown) {
  return error instanceof LibraryReadError && [401, 403, 404].includes(error.status);
}

function exact<T extends { id: string }>(items: readonly T[], id: string) {
  const [match, ...others] = items.filter((item) => item.id === id);
  if (!match) throw new LibraryReadError(404);
  if (others.length) throw new Error("Duplicate Library reference");
  return match;
}

async function readHistory(id: string, context: RequestContext) {
  const { models = [], files } = await filesResource(id).read(context);
  if (!Array.isArray(files) || !models.every((model) => nonempty(model.id) && nonempty(model.name))) {
    throw new Error("Invalid Library file history");
  }
  return { models, files };
}

function validRevision({ id, file_name }: FileRevision) {
  return nonempty(id) && nonempty(file_name);
}

function revisionSize(size: number | null) {
  if (size != null && (!Number.isSafeInteger(size) || size < 0)) throw new Error("Invalid revision size");
  return projectSize(size);
}

function revisionSelection(history: ProjectHistory, id: string) {
  const revisions = history.files.flatMap((file) => file.revisions);
  if (!revisions.every(validRevision)) throw new Error("Invalid Library revision");
  const { size } = exact(revisions, id);
  const { label } = exact(revisionChoices(history), id);
  return [label, revisionSize(size)].filter(Boolean).join(" · ");
}

function validEntry({ file_name, revision_number }: Entry) {
  return nonempty(file_name) && Number.isSafeInteger(revision_number) && revision_number > 0;
}

function snapshotSelection({ name, files, file_count }: Detail) {
  if (!nonempty(name) || files.length !== file_count || !files.every(validEntry))
    throw new Error("Invalid Library snapshot");
  const choices = files.slice(0, 3).map((file) => `${file.file_name}, revision ${file.revision_number}`);
  if (files.length > choices.length) choices.push(`+${files.length - choices.length} more`);
  return [name, choices.join("; ")].filter(Boolean).join(" · ");
}

async function resolve(target: LibraryTarget, context: RequestContext): Promise<ResolvedReference> {
  const { project_id } = target;
  const project = await projectResource(project_id).read(context);
  if (!nonempty(project.id) || !nonempty(project.title)) throw new Error("Invalid Library project");
  if (project.id !== project_id) throw new LibraryReadError(404);
  return exactReference(target, project.title, context);
}

async function exactReference(
  { project_id, model_id, revision_id, snapshot_id }: LibraryTarget,
  title: string,
  context: RequestContext,
): Promise<ResolvedReference> {
  const href = projectAddress(project_id);
  if (model_id !== undefined) {
    const { models } = await readHistory(project_id, context);
    return {
      title,
      label: kinds.model,
      selection: exact(models, model_id).name,
      href: `${href}#model-${encodeURIComponent(model_id)}`,
    };
  }
  if (revision_id !== undefined) {
    const history = await readHistory(project_id, context);
    return {
      title,
      label: kinds.revision,
      selection: revisionSelection(history, revision_id),
      href: `${href}#revision-${encodeURIComponent(revision_id)}`,
    };
  }
  if (snapshot_id !== undefined) {
    const snapshot = await snapshotResource(project_id, snapshot_id).read(context);
    if (snapshot.id !== snapshot_id || snapshot.project_id !== project_id) throw new LibraryReadError(404);
    return {
      title,
      label: kinds.snapshot,
      selection: snapshotSelection(snapshot),
      href: `${href}#snapshot-${encodeURIComponent(snapshot_id)}`,
    };
  }
  return { title, label: kinds.project, selection: title, href };
}

export function referenceResource(target: LibraryTarget): Resource<ResolvedReference> {
  return {
    owner: projectsOwner,
    key: ["design-reference", target],
    async read(context) {
      try {
        return await resolve(target, context);
      } catch (error) {
        context.signal.throwIfAborted();
        if (error instanceof LibraryReadError) throw error;
        throw new Error("Could not verify this Library reference");
      }
    },
  };
}

interface ChoiceInput {
  readonly projectId: string;
  readonly kind: ReferenceKind;
}

async function readChoices(
  { projectId, kind }: ChoiceInput,
  context: RequestContext,
): Promise<readonly ReferenceChoice[]> {
  if (kind === "snapshot") {
    const { snapshots } = await snapshotsResource(projectId).read(context);
    return snapshots.map(({ id, name }) => ({ id, label: name }));
  }
  const history = await readHistory(projectId, context);
  if (kind === "model") return history.models.map(({ id, name }) => ({ id, label: name }));
  return revisionChoices(history);
}

export function choicesResource(input: ChoiceInput): Resource<readonly ReferenceChoice[]> {
  return {
    owner: projectsOwner,
    key: ["design-reference-choices", input],
    read: (context) => readChoices(input, context),
  };
}
