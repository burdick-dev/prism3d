import { useMutation, useQueryClient } from "@tanstack/react-query";
import { type ProjectHistory, type ProjectModel, writeProjectJson } from "./file-api";
import { isNonEmptyString, projectApi } from "./library-api";
import { filesKey } from "./use-library";
import { refreshWorkingDirectory } from "./working-directory";

const fallback = "Could not save the model change. Try again.";

function useModelChange<Input, Result>(
  projectId: string,
  change: (input: Input) => Promise<Result>,
  update: (history: ProjectHistory, result: Result) => ProjectHistory,
) {
  const client = useQueryClient();
  return useMutation({
    mutationFn: change,
    networkMode: "always",
    onSuccess: async (result) => {
      void refreshWorkingDirectory(client, projectId);
      // Preserve a confirmed change even if the next read fails.
      const queryKey = filesKey(projectId);
      await client.cancelQueries({ queryKey });
      // The confirmation describes the new model, not its published paths.
      client.setQueryData<ProjectHistory>(
        queryKey,
        (history) => history && update({ ...history, generation: undefined }, result),
      );
      void client.invalidateQueries({ queryKey });
    },
  });
}

function writeName(projectId: string, modelId: string | undefined, name: string) {
  const models = `${projectApi(projectId)}/models`;
  if (!modelId) return writeProjectJson(models, "POST", { name }, fallback);
  return writeProjectJson(`${models}/${encodeURIComponent(modelId)}`, "PUT", { name }, fallback);
}

function withModel(history: ProjectHistory, model: ProjectModel) {
  const models = [...(history.models ?? [])];
  const index = models.findIndex(({ id }) => id === model.id);
  if (index === -1) models.push(model);
  else models[index] = model;
  return { ...history, models };
}

export function useNameModel(projectId: string, modelId?: string) {
  async function save(name: string): Promise<ProjectModel> {
    const reply = await writeName(projectId, modelId, name);
    const validId = modelId ? reply?.id === modelId : isNonEmptyString(reply?.id);
    if (!validId || reply.name !== name) throw new Error(fallback);
    return reply;
  }
  return useModelChange(projectId, save, withModel);
}

type Assignment = { fileId: string; modelId: string | null };

function withAssignment(history: ProjectHistory, { fileId, modelId }: Assignment) {
  const files = history.files.map((file) => (file.id === fileId ? { ...file, model_id: modelId } : file));
  return { ...history, files };
}

export function useAssignModel(projectId: string) {
  async function assign({ fileId, modelId }: Assignment) {
    const path = `${projectApi(projectId)}/files/${encodeURIComponent(fileId)}/model`;
    const reply = await writeProjectJson(path, "PUT", { model_id: modelId }, fallback);
    if (reply?.file_id !== fileId || reply.model_id !== modelId) throw new Error(fallback);
    return { fileId, modelId };
  }
  return useModelChange(projectId, assign, withAssignment);
}
