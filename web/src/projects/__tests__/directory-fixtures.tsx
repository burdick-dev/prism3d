import { render } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { ProjectsApp } from "../app";
import { workshop } from "./fixtures";

export const detail = "/api/projects/library/bracket";
export const endpoint = `${detail}/working-directory`;
export const scan = `${detail}/external-changes/scan`;
export const apply = `${detail}/external-changes/apply`;
export const directory = "Projects/Desk bracket [a2bc1234abcd]";
export const ready = { directory, location_id: workshop.id, ready: true, published: true };
export const pending = { ...ready, ready: false, published: false };
export const project = {
  id: "bracket",
  title: "Desk bracket",
  source_url: "https://models.example/bracket",
  creator: null,
  license: null,
  file_name: "assembly.3mf",
  revision_id: "import",
  location_id: workshop.id,
  location_name: workshop.name,
  location_revision: "1",
  file_count: 2,
  can_move: true,
};
const revision = {
  id: "import",
  file_name: "assembly.3mf",
  parent_revision_id: null,
  derivation: null,
  origin: "manual_import",
  saved_at: "2026-04-03T13:12:11Z",
  saved_by: "maker",
  size: 2000,
  sha256: "a".repeat(64),
};
export const mesh = { ...revision, id: "clip", file_name: "clip.obj", origin: "local_upload" };
export const history = {
  models: [{ id: "clamp", name: "Clamp" }],
  files: [
    { id: "plate", model_id: null, kind: "print", file_name: revision.file_name, revisions: [revision] },
    { id: "part", model_id: "clamp", kind: "mesh", file_name: mesh.file_name, revisions: [mesh] },
  ],
};

export function openProject(reply: { body?: unknown; status?: number }, can_move = true, files: unknown = history) {
  const api = fakeApi({
    [`GET ${detail}`]: { body: { ...project, can_move } },
    [`GET ${detail}/files`]: { body: files },
    [`GET ${endpoint}`]: reply,
  });
  window.history.replaceState(null, "", "/projects/library/bracket");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  return { api, user };
}
