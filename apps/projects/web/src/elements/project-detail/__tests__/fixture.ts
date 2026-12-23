import { fireEvent, within } from "@testing-library/dom";
import type { Directory } from "../../../project-files/directory-api";
import type { ExternalChange, Scan } from "../../../project-files/external-api";
import type { FileRevision, ProjectFile, ProjectHistory } from "../../../project-files/file-api";
import type { Detail, Summary } from "../../../project-files/snapshots-api";
import { projectsFixture } from "../../../screen/__tests__/fixture";
import type { Project } from "../../../screen/library";
import { element } from "../project-detail";

export const detail = "/api/projects/library/bracket";
export const directoryPath = `${detail}/working-directory`;
export const scanPath = `${detail}/external-changes/scan`;
export const applyPath = `${detail}/external-changes/apply`;
export const warehouse = `${detail}/snapshots`;
const saved = "2026-04-03T13:12:11Z";
export const archive = {
  id: "nas",
  name: "Design archive",
  kind: "filesystem",
  available: true,
  is_default: false,
} as const;

export const project: Project = {
  id: "bracket",
  title: "Desk bracket",
  creator: "Mina",
  license: "CC0",
  source_url: "https://models.example/bracket",
  file_name: "plate.3mf",
  revision_id: "import",
  file_count: 3,
  location_id: "workshop",
  location_revision: "1",
  location_name: "Workshop Library",
  can_move: true,
  original: { file_name: "plate.3mf", size: 1600, sha256: "a".repeat(64) },
};

const imported: FileRevision = {
  id: "import",
  file_name: "plate.3mf",
  parent_revision_id: null,
  derivation: null,
  origin: "manual_import",
  saved_at: saved,
  size: 1600,
  saved_by: "p1",
  sha256: "a".repeat(64),
};
export const mesh: FileRevision = {
  ...imported,
  id: "clip",
  file_name: "clip.obj",
  origin: "local_upload",
  size: 300,
  pinned: true,
};
export const branch: FileRevision = {
  ...mesh,
  id: "wide",
  file_name: "wide.obj",
  parent_revision_id: "clip",
  origin: "parent",
  pinned: false,
  retention: "outside",
};
export const latest: FileRevision = {
  ...branch,
  id: "thin",
  file_name: "thin.obj",
  session: 1,
};
export const sliced: FileRevision = {
  ...mesh,
  id: "slice",
  file_name: "job.gcode",
  size: null,
  pinned: false,
  derivation: { revision_ids: ["wide"], tool: "Studio", settings: "Fine" },
};
export const part: ProjectFile = {
  id: "part",
  file_name: mesh.file_name,
  kind: "mesh",
  model_id: "clamp",
  revisions: [mesh, branch, latest],
};
export const history: ProjectHistory = {
  generation: 7,
  models: [
    { id: "clamp", name: "Clamp" },
    { id: "empty", name: "Empty model" },
  ],
  files: [
    { id: "plate", file_name: imported.file_name, kind: "print", model_id: null, revisions: [imported] },
    part,
    { id: "job", file_name: sliced.file_name, kind: "sliced", model_id: null, revisions: [sliced] },
  ],
};
export const publication: Directory = {
  directory: "Projects/Desk bracket",
  location_id: project.location_id,
  location_revision: project.location_revision,
  generation: history.generation ?? 7,
  ready: true,
  published: true,
  files: [
    { id: "plate", revision_id: "import", path: "Plates/plate.3mf" },
    { id: "part", revision_id: "thin", path: "Models/Clamp/working.obj" },
    { id: "job", revision_id: "slice", path: "Sliced/job.gcode" },
  ],
};
export const summary: Summary = {
  id: "baseline",
  name: "Baseline",
  release: false,
  description: "First complete set",
  created_by: "p1",
  created_at: saved,
  generation: 7,
  file_count: 1,
};
export const snapshot: Detail = {
  ...summary,
  project_id: "bracket",
  title: project.title,
  source_url: null,
  creator: null,
  license: null,
  models: [{ id: "clamp", name: "Clamp" }],
  files: [
    {
      id: "part",
      model_id: "clamp",
      file_name: "wide.obj",
      kind: "mesh",
      revision_id: "wide",
      revision_number: 2,
      size: 300,
      sha256: mesh.sha256,
      origin: "parent",
      parent_revision_id: "clip",
      derivation: null,
    },
  ],
  dependencies: [
    {
      id: "part",
      model_id: "clamp",
      file_name: "clip.obj",
      kind: "mesh",
      revision_id: "clip",
      revision_number: 1,
      size: 300,
      sha256: mesh.sha256,
      origin: "local_upload",
      parent_revision_id: null,
      derivation: null,
    },
  ],
};
export const conflict: ExternalChange = {
  kind: "conflict",
  path: "Models/Clamp/working.obj",
  previous_path: null,
  file_id: "part",
  revision_id: "clip",
  revision_number: 1,
  model_id: "clamp",
  size: 2250,
  sha256: "b".repeat(64),
};
export const scan: Scan = { generation: 7, location_revision: "1", changes: [conflict] };

type Routes = Parameters<typeof projectsFixture>[0];

export function fixture({
  record = project,
  files = history,
  path = "/library/bracket",
  routes = {},
  ingressPath = "",
}: {
  record?: Project;
  files?: ProjectHistory;
  path?: string;
  routes?: Routes;
  ingressPath?: string;
} = {}) {
  const api = projectsFixture(
    {
      [`GET ${ingressPath}${detail}`]: { body: record },
      [`GET ${ingressPath}${detail}/files`]: { body: files },
      ...routes,
    },
    { path, ingressPath },
  );
  const root = api.mount("projects-project-detail", element, { projectId: record.id });
  return { ...api, root, ui: within(root) };
}

export function hash(fragment: string, native = false) {
  window.history.replaceState(null, "", fragment);
  window.dispatchEvent(native ? new HashChangeEvent("hashchange") : new Event("hashchange"));
}

export function setText(input: HTMLElement, value: string) {
  fireEvent.input(input, { target: { value } });
}
