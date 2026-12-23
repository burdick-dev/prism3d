import type { Mutation } from "@prism3d/shared/runtime";
import { errorMessage, projectApi, projectResource } from "../screen/library";
import { projectsOwner } from "../screen/owner";
import {
  type Derivation,
  derivation,
  directoryKey,
  type FileRevision,
  filesResource,
  model,
  object,
  type ProjectHistory,
  type ProjectModel,
  projectWrite,
  revisionPath,
} from "./file-api";

export type MetadataAction =
  | { kind: "name"; modelId?: string | undefined; name: string }
  | { kind: "assign"; fileId: string; modelId: string | null }
  | { kind: "pin"; revisionId: string; pinned: boolean }
  | { kind: "inputs"; revisionId: string; inputs: Derivation };

type Apply = (history: ProjectHistory) => ProjectHistory;
type Outcome = { kind: "saved"; apply: Apply } | { kind: "refused"; message: string };

const modelFailure = "Could not save the model change. Try again.";
const pinFailure = "Could not confirm the pin change. Try again.";
const inputsFailure = "Could not record inputs. Check the revision and try again.";

function fallback(action: MetadataAction) {
  if (action.kind === "pin") return pinFailure;
  if (action.kind === "inputs") return inputsFailure;
  return modelFailure;
}

function operation(id: string, action: MetadataAction) {
  switch (action.kind) {
    case "name": {
      const models = `${projectApi(id)}/models`;
      const body = { name: action.name };
      return action.modelId
        ? { path: `${models}/${encodeURIComponent(action.modelId)}`, body, method: "PUT" as const }
        : { path: models, body, method: "POST" as const };
    }
    case "assign":
      return {
        path: `${projectApi(id)}/files/${encodeURIComponent(action.fileId)}/model`,
        method: "PUT" as const,
        body: { model_id: action.modelId },
      };
    case "pin":
      return {
        path: `${revisionPath(id, action.revisionId)}/pin`,
        method: "PUT" as const,
        body: { pinned: action.pinned },
      };
    case "inputs":
      return { path: `${revisionPath(id, action.revisionId)}/inputs`, method: "PUT" as const, body: action.inputs };
    default: {
      const exhaustive: never = action;
      return exhaustive;
    }
  }
}

function withModel(history: ProjectHistory, next: ProjectModel): ProjectHistory {
  const models = [...(history.models ?? [])];
  const index = models.findIndex(({ id }) => id === next.id);
  if (index < 0) models.push(next);
  else models[index] = next;
  return { ...history, generation: undefined, models };
}

function withRevision(
  history: ProjectHistory,
  target: string,
  edit: (revision: FileRevision) => FileRevision,
): ProjectHistory {
  return {
    ...history,
    files: history.files.map((file) => ({
      ...file,
      revisions: file.revisions.map((revision) => {
        const next = edit(revision);
        return revision.id === target ? { ...next, retention: undefined } : next;
      }),
    })),
  };
}

function confirm(action: MetadataAction, data: unknown): Apply | undefined {
  if (!object(data)) return;
  switch (action.kind) {
    case "name":
      if (model(data) && data.name === action.name && (!action.modelId || data.id === action.modelId))
        return (history) => withModel(history, data);
      return;
    case "assign":
      if (data["file_id"] !== action.fileId || data["model_id"] !== action.modelId) return;
      return (history) => ({
        ...history,
        generation: undefined,
        files: history.files.map((file) => (file.id === action.fileId ? { ...file, model_id: action.modelId } : file)),
      });
    case "pin":
      if (data["pinned"] !== action.pinned) return;
      return (history) =>
        withRevision(history, action.revisionId, (revision) =>
          revision.id === action.revisionId ? { ...revision, pinned: action.pinned } : revision,
        );
    case "inputs":
      if (
        !derivation(data) ||
        data.revision_ids.length !== action.inputs.revision_ids.length ||
        !data.revision_ids.every((id, index) => id === action.inputs.revision_ids[index])
      )
        return;
      return (history) =>
        withRevision(history, action.revisionId, (revision) => {
          if (revision.id === action.revisionId) return { ...revision, derivation: data };
          return data.revision_ids.includes(revision.id) ? { ...revision, retention: undefined } : revision;
        });
    default: {
      const exhaustive: never = action;
      return exhaustive;
    }
  }
}

export function metadataMutation(
  id: string,
  current: () => ProjectHistory | undefined,
): Mutation<MetadataAction, Outcome> {
  const resource = filesResource(id);
  return {
    owner: projectsOwner,
    record: () => projectResource(id).key,
    async write(action, context) {
      const { path, method, body } = operation(id, action);
      const reply = await projectWrite(context, path, method, body).catch(() => undefined);
      if (reply?.status === (method === "POST" ? 201 : 200)) {
        const apply = confirm(action, reply.data);
        if (apply) return { kind: "saved", apply };
      }
      const data = reply?.data;
      return { kind: "refused", message: errorMessage(object(data) ? data["error"] : undefined, fallback(action)) };
    },
    effects(outcome, action, cache) {
      if (outcome.kind === "saved") {
        const history = current();
        if (history) cache.replace(resource, outcome.apply(history));
        if (action.kind !== "pin") cache.invalidate(directoryKey(id));
      }
      if (outcome.kind === "saved" || action.kind === "pin" || action.kind === "inputs") cache.invalidate(resource.key);
    },
  };
}
