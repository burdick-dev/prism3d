import { expect, jest, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { ProjectsApp } from "../app";
import type { Project } from "../data/library-api";
import { detail, endpoint, history, mesh, project, ready } from "./directory-fixtures";
import { archive, storagePath, workshop } from "./fixtures";

const library = "/library";
const path = `${library}/bracket`;
const original = { file_name: "bracket.step", size: mesh.size, sha256: mesh.sha256 };
const local = {
  ...project,
  source_url: null,
  kind: "exchange",
  file_name: original.file_name,
  file_count: 1,
  original,
} satisfies Project;
const exact = `${detail}/revisions/import/original`;

function setup(record: Project = local, address = path, origin = "attributed_import") {
  const revision = { ...mesh, id: record.revision_id, file_name: record.file_name, origin, pinned: false };
  const file = {
    id: "part",
    model_id: "clamp",
    kind: record.kind ?? "print",
    file_name: record.file_name,
    revisions: [revision],
  };
  const api = fakeApi({
    "GET /api/projects/library": { body: { storage_configured: true, projects: [record] } },
    "GET /api/projects/designs": { body: { scope: "maker", revision: "1", items: [] } },
    [`GET ${detail}`]: { body: record },
    [`GET ${detail}/files`]: { body: { models: history.models, generation: 1, files: [file] } },
  });
  window.history.replaceState(null, "", address);
  const user = userEvent.setup();
  render(<ProjectsApp />);
  return { api, user };
}

test.each([
  ["source", "bracket.FCStd", "Source"],
  ["exchange", "bracket.step", "Exchange"],
  ["mesh", "bracket.stl", "Mesh"],
] as const)("a searchable local %s project has no listing or package facts", async (kind, file_name, label) => {
  const { user } = setup(
    { ...local, kind, file_name, original: { ...original, file_name }, details: { plate_count: 2 } },
    library,
  );
  await user.type(await screen.findByRole("searchbox", { name: "Search projects" }), "desk");
  const row = within(screen.getByRole("listitem"));
  expect(row.getByRole("link", { name: "Desk bracket" }).getAttribute("href")).toBe(path);
  expect(row.queryAllByText(/3MF|plates/i).length).toBe(0);
  expect(row.getByText("Local file")).toBeTruthy();
  expect(row.getAllByText(label).length).toBeGreaterThan(0);
  expect(row.getByText("1 file")).toBeTruthy();
});

test("the first STEP revision offers its exact original, not a package rebuild", async () => {
  setup({ ...local, details: { profile_title: "Print profile", plate_count: 2 } });
  const row = within(await screen.findByRole("group", { name: "bracket.step, revision 1" }));
  expect(row.queryAllByRole("link", { name: "Download 3MF" }).length).toBe(0);
  expect(row.queryAllByText(/rebuilt|plate/i).length).toBe(0);
  expect(row.getByRole("heading", { name: "bracket.step" })).toBeTruthy();
  expect(row.getByText("Revision 1 · Imported file")).toBeTruthy();
  expect(row.queryByText(/own design/i)).toBeNull();
  expect(row.getByText("Preview not supported")).toBeTruthy();
  expect(row.getByRole("button", { name: /Save revision from bracket.step/ })).toBeTruthy();
  expect(row.getByRole("button", { name: /Pin bracket.step/ })).toBeTruthy();
  const download = row.getByRole("link", { name: "Download original", description: /bracket\.step.*2 kB/ });
  expect(download.getAttribute("href")).toBe(exact);
  expect(row.getByText(original.sha256)).toBeTruthy();
  expect(screen.queryByRole("link", { name: /View on/ })).toBeNull();
  expect(screen.getByText("Local file")).toBeTruthy();
  expect(screen.getAllByText("Exchange").length).toBeGreaterThan(0);
});

test.each([{ summary: true }, { summary: false }])("mesh preview uses original ($summary)", async ({ summary }) => {
  const file_name = "bracket.obj";
  const { user } = setup(
    { ...local, kind: "mesh", file_name, original: summary ? { ...original, file_name } : undefined },
    path,
    "local_upload",
  );
  const row = within(await screen.findByRole("group", { name: "bracket.obj, revision 1" }));
  expect(row.getByText("Revision 1 · Local upload")).toBeTruthy();
  await user.click(row.getByRole("button", { name: /Preview bracket.obj/ }));
  const dialog = within(await screen.findByRole("dialog", { name: /Preview bracket.obj/ }));
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("not_available");
  expect(dialog.getByRole("link", { name: "Download original" }).getAttribute("href")).toBe(exact);
});

test("history failure leaves an opaque original available without suggesting a rebuild", async () => {
  const { api } = setup();
  api.route(`GET ${detail}/files`, { status: 503 });
  await screen.findByRole("alert");
  expect(screen.getByRole("link", { name: "Download original" }).getAttribute("href")).toBe(exact);
  expect(screen.queryAllByRole("link", { name: /3MF/ }).length).toBe(0);
  expect(screen.queryByText(/imported 3MF/)).toBeNull();
});

test("an opaque file never polls for package details or shows stale Discover media", async () => {
  jest.useFakeTimers();
  try {
    const { api } = setup({
      ...local,
      details_pending: true,
      discovery: { thumbnail_url: "https://example.com/stale.png", snippet: "Unrelated listing" },
    });
    await act(async () => {});
    expect(screen.getByRole("heading", { name: "Desk bracket" })).toBeTruthy();
    await act(async () => jest.advanceTimersByTime(1500));
    expect(api.sent("GET", detail)).toHaveLength(1);
    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.queryByText("Unrelated listing")).toBeNull();
  } finally {
    jest.useRealTimers();
  }
});

test("a local 3MF without a listing keeps embedded facts and both downloads", async () => {
  const file_name = "bracket.3mf";
  setup({
    ...local,
    file_name,
    original: { ...original, file_name },
    kind: undefined,
    details: { has_cover: true, plate_count: 1 },
  });
  const row = within(await screen.findByRole("group", { name: "bracket.3mf, revision 1" }));
  expect(screen.getByText("Local file")).toBeTruthy();
  expect(screen.queryByRole("link", { name: /View on/ })).toBeNull();
  expect(screen.getByRole("img").getAttribute("src")).toBe(`${detail}/cover`);
  expect(row.getByText(/Imported file.*1 plate/)).toBeTruthy();
  expect(row.getByRole("link", { name: "Download original" }).getAttribute("href")).toBe(exact);
  expect(row.getByRole("link", { name: "Download 3MF" }).getAttribute("href")).toBe(
    `${detail}/revisions/import/download`,
  );
});

test("moving a local project accepts a null listing and retains its original", async () => {
  const { api, user } = setup();
  api.route(`GET ${storagePath}`, { body: { locations: [workshop, archive] } });
  api.route(`POST ${detail}/move`, {
    body: { ...local, location_id: archive.id, location_name: archive.name, location_revision: "2" },
  });
  await user.click(await screen.findByRole("button", { name: "Move project" }));
  const dialog = within(screen.getByRole("dialog"));
  await user.selectOptions(await dialog.findByRole("combobox", { name: "To" }), archive.id);
  expect(dialog.getByText("Local file · bracket.step")).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "Move project" }));
  expect(await screen.findByText(archive.name)).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByRole("link", { name: "Download original" }).getAttribute("href")).toBe(exact);
});

test("My Designs opens the local project and resolves its exact first revision", async () => {
  const { user } = setup(local, "/projects/workspace");
  const recent = within(await screen.findByRole("region", { name: "In your Library" }));
  const open = await recent.findByRole("link", { name: "Desk bracket" });
  expect(recent.queryAllByText("3MF").length).toBe(0);
  await user.click(open);
  await user.click(await screen.findByRole("link", { name: "Add to My Designs" }));
  await user.click(await screen.findByRole("button", { name: "File revision" }));
  await user.selectOptions(await screen.findByRole("combobox", { name: "File revision" }), "import");
  const preview = await screen.findByRole("region", { name: "Selection" });
  expect(within(preview).getByText("Clamp · bracket.step, revision 1 · 2 kB")).toBeTruthy();
});

test.each([{ digest: true }, { digest: false }])("snapshot uses original (digest: $digest)", async ({ digest }) => {
  const { api } = setup({ ...local, can_move: false }, `${path}#snapshot-fit`);
  const published = { id: "part", revision_id: "import", path: "Clamp/bracket.step" };
  api.route(`GET ${endpoint}`, { body: { ...ready, location_revision: "1", generation: 1, files: [published] } });
  const snapshot = {
    id: "fit",
    name: "Fit check",
    generation: 1,
    description: null,
    file_count: 1,
    release: false,
    created_at: mesh.saved_at,
    created_by: mesh.saved_by,
  };
  const file = {
    ...original,
    sha256: digest ? original.sha256 : null,
    id: "part",
    model_id: "clamp",
    kind: "exchange",
    origin: "attributed_import",
    revision_id: "import",
    revision_number: 1,
    derivation: null,
    parent_revision_id: null,
  };
  api.route(`GET ${detail}/snapshots`, { body: { snapshots: [snapshot] } });
  api.route(`GET ${detail}/snapshots/fit`, {
    body: {
      ...snapshot,
      source_url: null,
      project_id: local.id,
      title: local.title,
      creator: null,
      license: null,
      models: history.models,
      files: [file],
      dependencies: [],
    },
  });
  const panel = within(await screen.findByRole("region", { name: "Snapshots" }));
  const link = await panel.findByRole("link", { name: "Download bracket.step, revision 1" });
  expect(link.getAttribute("href")).toBe(exact);
  expect(panel.getByRole("link", { name: "Download ZIP" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Download project.json" }).getAttribute("href")).toBe(
    `${detail}/project.json`,
  );
  expect(screen.getByText("Clamp/bracket.step")).toBeTruthy();
  expect(screen.queryAllByText(/rebuilt/i).length).toBe(0);
});
