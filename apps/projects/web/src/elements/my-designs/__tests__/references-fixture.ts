import type { Design } from "../../../designs/model";
import type { Project } from "../../../screen/library";
import { details, hinge, library, setup } from "./fixture";

export const project: Project = {
  id: "bracket",
  title: "Desk bracket",
  source_url: "https://models.example/bracket",
  creator: "Maker",
  license: null,
  file_name: "assembly.3mf",
  revision_id: "import",
  location_id: "local",
  location_name: "Workshop",
  location_revision: "1",
  can_move: false,
};
export const detail = "/api/projects/library/bracket";
export const href = "/library/bracket";
export const handoff = "/workspace?add=bracket";
export const projectRead = `GET ${detail}`;
export const filesRead = `GET ${detail}/files`;
export const snapshotsRead = `GET ${detail}/snapshots`;
export const target = { project_id: project.id };
const original = {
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
export const mesh = { ...original, id: "clip", file_name: "clip.obj", origin: "local_upload" };
const latest = { ...mesh, id: "new-save", file_name: "latest.obj", parent_revision_id: mesh.id };
export const revision = { ...target, revision_id: mesh.id };
export const saved: Design = {
  ...hinge,
  id: "experiment",
  details: { ...details, title: "Wider jaws", notes: "Try PETG" },
  target: revision,
};
export const part = {
  id: "part",
  model_id: "clamp",
  kind: "mesh",
  file_name: mesh.file_name,
  revisions: [mesh, latest],
};
export const files = {
  generation: 2,
  models: [{ id: "clamp", name: "Clamp" }],
  files: [{ id: "plate", model_id: null, kind: "print", file_name: original.file_name, revisions: [original] }, part],
};
export const frozen = {
  id: "fit",
  name: "Test fit",
  generation: 1,
  file_count: 1,
  description: null,
  release: true,
  created_at: mesh.saved_at,
  created_by: "maker",
};
export const capture = {
  ...frozen,
  project_id: project.id,
  title: project.title,
  source_url: project.source_url,
  creator: project.creator,
  license: project.license,
  models: files.models,
  dependencies: [],
  files: [
    {
      id: "part",
      file_name: mesh.file_name,
      revision_id: mesh.id,
      revision_number: 1,
      model_id: "clamp",
      kind: "mesh",
      size: mesh.size,
      sha256: mesh.sha256,
      origin: mesh.origin,
      parent_revision_id: mesh.parent_revision_id,
      derivation: mesh.derivation,
    },
  ],
};

export const routes = {
  [library]: { body: { projects: [project], storage_configured: true } },
  [projectRead]: { body: project },
  [filesRead]: { body: files },
  [snapshotsRead]: { body: { snapshots: [frozen] } },
  [`${snapshotsRead}/fit`]: { body: capture },
};

export function setupReference(options: Parameters<typeof setup>[0] = {}) {
  return setup({ ...options, routes: { ...routes, ...options.routes } });
}
