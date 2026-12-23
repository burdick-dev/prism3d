import type { BrowserRuntime, Mutation } from "@prism3d/shared/runtime";
import { type Derivation, refreshFilesKeys } from "../project-files/file-api";
import { errorMessage, isNonEmptyString, projectApi, projectResource } from "../screen/library";
import { projectsOwner } from "../screen/owner";
import { upload } from "../screen/upload";
import type { Problem } from "./file-problems";
import { object } from "./receipt";

export interface FileSave {
  readonly id: string;
  readonly saveId: string;
  readonly file: File;
  readonly listing: string;
  readonly parentId: string | undefined;
  readonly modelId: string;
  readonly derivation: Derivation | undefined;
}

interface Write {
  readonly id: string;
  readonly replay: boolean;
  draft: FileSave | undefined;
}

type Outcome = { status: "saved" } | { status: "rejected" | "uncertain"; problem: Problem };
const fallback = "Could not save the file. Try again.";

function body(save: FileSave) {
  const form = new FormData();
  form.set("save_id", save.saveId);
  form.set("file", save.file);
  if (save.listing) form.set("source_url", save.listing);
  if (save.parentId) form.set("parent_revision_id", save.parentId);
  else if (save.modelId) form.set("model_id", save.modelId);
  if (save.derivation) form.set("derivation", JSON.stringify(save.derivation));
  return form;
}

const writeFile: Mutation<Write, Outcome> = {
  owner: projectsOwner,
  record: ({ id }) => projectResource(id).key,
  async write({ id, replay, draft }, context) {
    if (!draft) throw new Error("Missing file to save.");
    const response = await upload(context, `${projectApi(id)}/files`, body(draft), fallback);
    const reply: unknown = await response.json().catch(() => null);
    const data = object(reply) ? reply : {};
    if (
      [200, 201].includes(response.status) &&
      isNonEmptyString(data["file_id"]) &&
      isNonEmptyString(data["revision_id"])
    ) {
      return { status: "saved" };
    }
    const message = errorMessage(data["error"], fallback);
    if (!replay && [413, 422].includes(response.status))
      return { status: "rejected", problem: { code: "rejected", message } };
    // A refusal of the replay cannot disprove a commit of the original save.
    return { status: "uncertain", problem: { code: "uncertain", message } };
  },
  effects(outcome, { id }, cache) {
    if (outcome.status === "saved") cache.invalidate(...refreshFilesKeys(id));
  },
};

export async function saveFile(runtime: BrowserRuntime, draft: FileSave, replay: boolean): Promise<Outcome> {
  const input: Write = { id: draft.id, replay, draft };
  try {
    return await runtime.mutate(writeFile, input);
  } catch {
    return {
      status: "uncertain",
      problem: { code: "uncertain", message: "Could not confirm the file save. Try again." },
    };
  } finally {
    // Do not retain the local file through the runtime's completed mutation.
    input.draft = undefined;
  }
}
