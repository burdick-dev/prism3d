import { expect, test } from "bun:test";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems } from "../../__tests__/items";
import { ProjectsApp } from "../app";
import { detail, history, mesh, project } from "./directory-fixtures";

const path = "/api/projects/designs";
const read = `GET ${path}`;
const library = "/library/bracket";
const workspace = "/workspace";
const target = { project_id: project.id };
const revision = { ...target, revision_id: mesh.id };
const saved = {
  id: "experiment",
  status: "active",
  details: {
    title: "Wider jaws",
    notes: "Try PETG",
    stage: "idea",
    priority: "normal",
    source_url: null,
    printer_type: null,
    material: null,
  },
  target: revision,
};
const page = (items: unknown[], version = "v1", scope = "ada") => ({ body: { scope, revision: version, items } });
const frozen = {
  id: "fit",
  name: "Test fit",
  generation: 1,
  file_count: 1,
  description: null,
  release: true,
  created_at: mesh.saved_at,
  created_by: "maker",
};
const files = {
  ...history,
  generation: 2,
  files: [
    history.files[0],
    {
      ...history.files[1],
      revisions: [mesh, { ...mesh, id: "new-save", file_name: "latest.obj", parent_revision_id: mesh.id }],
    },
  ],
};

function setup(address = workspace, items: unknown[] = []) {
  const api = fakeApi({
    [read]: page(items),
    "GET /api/projects/library": { body: { projects: [project], storage_configured: true } },
    [`GET ${detail}`]: { body: { ...project, can_move: false } },
    [`GET ${detail}/files`]: { body: files },
    [`GET ${detail}/snapshots`]: { body: { snapshots: [frozen] } },
    [`GET ${detail}/snapshots/fit`]: {
      body: {
        ...frozen,
        project_id: project.id,
        title: project.title,
        models: history.models,
        dependencies: [],
        files: [
          {
            id: "part",
            file_name: mesh.file_name,
            revision_id: mesh.id,
            revision_number: 1,
            model_id: "clamp",
            kind: "mesh",
          },
        ],
      },
    },
  });
  window.history.replaceState(null, "", address);
  const user = userEvent.setup();
  render(<ProjectsApp standalone />);
  const click = async (name: string) => user.click(await screen.findByRole("button", { name }));
  return { api, user, click };
}

test("Library opens a private experiment for an exact older revision without copying a newer save", async () => {
  const { api, user, click } = setup(library);
  const add = await screen.findByRole("link", { name: "Add to My Designs" });
  await user.click(add);
  await click("File revision");
  const choice = await screen.findByRole("combobox", { name: "File revision" });
  await user.selectOptions(choice, mesh.id);
  const preview = within(await screen.findByRole("region", { name: "Selection" }));
  expect(preview.getByText(/clip\.obj, revision 1/)).toBeTruthy();
  expect(api.sent("POST", path)).toHaveLength(0);
  await user.type(screen.getByLabelText("Design title"), saved.details.title);
  await user.type(screen.getByLabelText("Private note"), saved.details.notes);
  api.route(`POST ${path}`, { status: 201, body: { id: saved.id } });
  api.route(read, page([saved], "v2"));
  await click("Add to My Designs");
  await screen.findByRole("heading", { name: "Linked to My Designs" });
  const [created] = firstItems(api.sent("POST", path), 1);
  expect(created.body).toEqual({ request_id: expect.any(String), details: saved.details, target: revision });
  expect(created.headers.get("X-Prism3D-Design-Scope")).toBe("ada");
  expect(window.location.search).toBe("");
  await click("My Designs");
  await click("Resume");
  const open = await screen.findByRole("link", { name: "Open project" });
  expect(open.getAttribute("href")).toBe(`${library}#revision-clip`);
  await user.click(open);
  expect(await screen.findByRole("heading", { name: project.title })).toBeTruthy();
  await waitFor(() => expect(document.activeElement?.id).toBe("revision-clip"));
  act(() => window.history.back());
  await screen.findByRole("heading", { name: saved.details.title });
  const returned = await screen.findByRole("link", { name: "Open project" });
  expect(document.activeElement === returned).toBe(true);
});

test("cancelling the Library handoff returns to its button and never creates a design", async () => {
  const { api, user, click } = setup(library);
  await user.click(await screen.findByRole("link", { name: "Add to My Designs" }));
  await click("Cancel");
  const add = await screen.findByRole("link", { name: "Add to My Designs" });
  expect(document.activeElement === add).toBe(true);
  expect(api.sent("POST", path)).toHaveLength(0);
});

test("a cancelled handoff preserves the original Library list selection and filter", async () => {
  const { user, click } = setup("/projects/library");
  await user.type(await screen.findByRole("searchbox", { name: "Search projects" }), "brack");
  await user.click(screen.getByRole("link", { name: project.title }));
  await user.click(await screen.findByRole("link", { name: "Add to My Designs" }));
  await click("Cancel");
  await user.click(await screen.findByRole("link", { name: "Back to Library" }));
  const restored = await screen.findByRole("link", { name: project.title });
  expect(screen.getByRole<HTMLInputElement>("searchbox", { name: "Search projects" }).value).toBe("brack");
  expect(document.activeElement === restored).toBe(true);
});

test("a revoked reference cannot be resumed from set aside even if the last queue read allowed it", async () => {
  const { api, click } = setup(workspace, [{ ...saved, status: "set_aside" }]);
  api.route(`GET ${detail}`, { status: 404 });
  await click("View details");
  await screen.findByText("Reference unavailable");
  expect(Boolean(screen.queryByRole("button", { name: "Resume" }))).toBe(false);
  await click("Change reference");
  await click("Cancel");
  expect(screen.getByText(saved.details.notes)).toBeTruthy();
});

test("a failed reference read can retry without falling back to the project", async () => {
  const { api, click } = setup(workspace, [saved]);
  api.route(`GET ${detail}/files`, { status: 503 });
  await click("Resume");
  await screen.findByRole("alert");
  expect(screen.queryByRole("link", { name: "Open project" })).toBeNull();
  api.route(`GET ${detail}/files`, { body: files });
  await click("Try again");
  expect((await screen.findByRole("link", { name: "Open project" })).getAttribute("href")).toBe(
    `${library}#revision-clip`,
  );
});

test("a denied file list suppresses the Library option, attribution and link", async () => {
  const { api, click } = setup(`${workspace}?add=bracket`);
  await screen.findByRole("heading", { name: project.title });
  api.route(`GET ${detail}/files`, { status: 403 });
  await click("File revision");
  await screen.findByText("Reference unavailable");
  expect(screen.queryAllByText(/Desk bracket/)).toHaveLength(0);
  expect(screen.queryByRole("link", { name: /View project/ })).toBeNull();
  api.route("GET /api/projects/library", {
    body: { projects: [{ ...project, id: "another", title: "Another project" }] },
  });
  await click("Choose another project");
  expect((await screen.findByRole<HTMLSelectElement>("combobox", { name: "Library project" })).value).toBe("");
  expect(screen.queryAllByText(/Desk bracket/)).toHaveLength(0);
});

test("a failed relink cannot silently overwrite a different reference on a new queue revision", async () => {
  const { api, click } = setup(workspace, [saved]);
  await click("Resume");
  await click("Change reference");
  await click("Project");
  api.route(`PUT ${path}`, { status: 503 });
  await click("Save reference");
  await screen.findByRole("alert");
  api.route(read, page([{ ...saved, target: null }], "changed"));
  fireEvent.focus(window);
  await screen.findByRole("button", { name: "Refresh My Designs" });
  expect(screen.queryByRole("button", { name: "Save reference" })).toBeNull();
});

test("returning to Library after a profile change discards the prior search", async () => {
  const { api, user, click } = setup("/projects/library");
  await user.type(await screen.findByRole("searchbox", { name: "Search projects" }), "brack");
  await user.click(screen.getByRole("link", { name: project.title }));
  await user.click(await screen.findByRole("link", { name: "Add to My Designs" }));
  await screen.findByRole("button", { name: "Project" });
  api.route(read, page([], "v1", "grace"));
  api.route("GET /api/projects/library", {
    body: { projects: [{ ...project, title: "Shared project" }], storage_configured: true },
  });
  fireEvent.focus(window);
  await screen.findByRole("heading", { name: "Shared project" });
  await click("Cancel");
  await user.click(await screen.findByRole("link", { name: "Back to Library" }));
  expect((await screen.findByRole<HTMLInputElement>("searchbox", { name: "Search projects" })).value).toBe("");
});

test("the Workspace picker allows separate experiments on one project and safely retries the same link", async () => {
  const { api, user, click } = setup(workspace, [saved]);
  await click("Add a design");
  await click("Choose from Library");
  const select = await screen.findByRole("combobox", { name: "Library project" });
  await user.selectOptions(select, project.id);
  expect(await screen.findByText(/1 design already links to this project/i)).toBeTruthy();
  await click("Project");
  await user.type(await screen.findByLabelText("Design title"), "Shorter jaws");
  api.route(`POST ${path}`, { status: 503 });
  await click("Add to My Designs");
  await screen.findByRole("alert");
  const other = { ...saved, id: "another", target, details: { ...saved.details, title: "Shorter jaws", notes: null } };
  api.route(`POST ${path}`, { body: { id: other.id } });
  api.route(read, page([saved, other], "v2"));
  await click("Retry save");
  expect(await screen.findByRole("heading", { name: "Linked to My Designs" })).toBeTruthy();
  const [first, retry] = firstItems(api.sent("POST", path), 2);
  expect(first.body).toEqual(retry.body);
  expect(first.body).toMatchObject({ target, details: { title: "Shorter jaws" } });
  await click("My Designs");
  expect(await screen.findByRole("article", { name: "Shorter jaws" })).toBeTruthy();
  expect(screen.getByRole("article", { name: saved.details.title })).toBeTruthy();
});

test("an idea can link to a model and later change to a frozen snapshot without replacing its notes", async () => {
  const { api, user, click } = setup(workspace, [{ ...saved, target: null }]);
  await click("Resume");
  await click("Link to Library");
  await user.selectOptions(await screen.findByRole("combobox", { name: "Library project" }), project.id);
  await click("Model");
  await user.selectOptions(await screen.findByRole("combobox", { name: "Model" }), "clamp");
  const model = { ...target, model_id: "clamp" };
  api.route(`PUT ${path}`, { body: { revision: "v2" } });
  api.route(read, page([{ ...saved, target: model }], "v2"));
  await click("Save reference");
  const open = await screen.findByRole("link", { name: "Open project" });
  expect(open.getAttribute("href")).toBe(`${library}#model-clamp`);
  expect(screen.getByText(saved.details.notes)).toBeTruthy();
  await click("Change reference");
  await click("Snapshot");
  await user.selectOptions(await screen.findByRole("combobox", { name: "Snapshot" }), "fit");
  const preview = within(await screen.findByRole("region", { name: "Selection" }));
  expect(preview.getByText(/Test fit/)).toBeTruthy();
  expect(preview.getByText(/clip\.obj/)).toBeTruthy();
  expect(preview.queryByText(/latest\.obj/)).toBeNull();
  const snapshot = { ...target, snapshot_id: "fit" };
  api.route(`PUT ${path}`, { body: { revision: "v3" } });
  api.route(read, page([{ ...saved, target: snapshot }], "v3"));
  await click("Save reference");
  expect((await screen.findByRole("link", { name: "Open project" })).getAttribute("href")).toBe(
    `${library}#snapshot-fit`,
  );
  expect(api.sent("PUT", path).map((request) => request.body)).toEqual([
    { revision: "v1", change: { action: "link", id: saved.id, target: model } },
    { revision: "v2", change: { action: "link", id: saved.id, target: snapshot } },
  ]);
});

test("a new access check hides cached Library data on resume, including during a delayed denial", async () => {
  const { api, click } = setup(workspace, [saved]);
  await click("Resume");
  await screen.findByRole("link", { name: "Open project" });
  expect(screen.getByText(project.title)).toBeTruthy();
  await click("Back to My Designs");
  const delayed = Promise.withResolvers<{ status: number }>();
  api.route(`GET ${detail}`, () => delayed.promise);
  await click("Resume");
  expect(screen.queryByText(project.title)).toBeNull();
  expect(screen.queryByRole("link", { name: "Open project" })).toBeNull();
  delayed.resolve({ status: 404 });
  expect(await screen.findByText("Reference unavailable")).toBeTruthy();
  expect(screen.getByText(saved.details.notes)).toBeTruthy();
  expect(screen.queryByText(/clip\.obj/)).toBeNull();
  expect(screen.queryByRole("link", { name: "Open project" })).toBeNull();
});

test("resume rechecks which revision this item points to, not just whether the old file still exists", async () => {
  const { api, click } = setup(workspace, [saved]);
  await screen.findByRole("article", { name: saved.details.title });
  api.route(read, page([{ ...saved, target: { ...target, revision_id: "new-save" } }], "changed"));
  await click("Resume");
  const open = await screen.findByRole("link", { name: "Open project" });
  expect(open.getAttribute("href")).toBe(`${library}#revision-new-save`);
  expect(document.activeElement?.contains(open)).toBe(true);
  expect(document.activeElement === document.body).toBe(false);
  expect(screen.getByText(/latest\.obj, revision 2/)).toBeTruthy();
});

test("resume discards the previous person's item when the session changed without a focus event", async () => {
  const { api, click } = setup(workspace, [saved]);
  await screen.findByRole("article", { name: saved.details.title });
  api.route(read, page([], "v1", "grace"));
  await click("Resume");
  await screen.findByRole("heading", { name: "What would you like to make?" });
  expect(screen.queryByText(saved.details.notes)).toBeNull();
  expect(screen.queryByRole("link", { name: "Open project" })).toBeNull();
});

test("regaining focus rechecks the exact reference even if the design revision is unchanged", async () => {
  const { api, click } = setup(workspace, [saved]);
  await click("Resume");
  await screen.findByRole("link", { name: "Open project" });
  api.route(`GET ${detail}`, { status: 403 });
  fireEvent.focus(window);
  await screen.findByText("Reference unavailable");
  expect(screen.queryByText(project.title)).toBeNull();
  expect(screen.queryByRole("link", { name: "Open project" })).toBeNull();
});

test("an interrupted creation cannot retry against a different selection", async () => {
  const { api, user, click } = setup(`${workspace}?add=bracket`);
  await click("Project");
  await user.type(await screen.findByLabelText("Design title"), "Private trial");
  fireEvent.focus(window);
  expect((await screen.findByRole<HTMLInputElement>("textbox", { name: "Design title" })).value).toBe("Private trial");
  api.route(`POST ${path}`, { status: 503 });
  await click("Add to My Designs");
  await screen.findByRole("button", { name: "Retry save" });
  expect(screen.queryByRole("combobox", { name: "Library project" })).toBeNull();
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Change" }).disabled).toBe(true);
  await click("Cancel");
  await screen.findByRole("button", { name: "Add a design" });
  expect(window.location.search).toBe("");
});

test("a temporary access check failure does not unlock a pending retry or lose its title", async () => {
  const { api, user, click } = setup(`${workspace}?add=bracket`);
  await click("Project");
  await user.type(await screen.findByLabelText("Design title"), "Trial");
  api.route(`POST ${path}`, { status: 503 });
  await click("Add to My Designs");
  await screen.findByRole("button", { name: "Retry save" });
  api.route(`GET ${detail}`, { status: 503 });
  fireEvent.focus(window);
  await screen.findByRole("button", { name: "Try again" });
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Change" }).disabled).toBe(true);
  api.route(`GET ${detail}`, { body: project });
  await click("Try again");
  expect((await screen.findByLabelText<HTMLInputElement>("Design title")).value).toBe("Trial");
});

test("the picker hides the project title on access loss rather than offering a fallback link", async () => {
  const { api, click } = setup(`${workspace}?add=bracket`);
  api.route(`GET ${detail}`, { status: 404 });
  await click("Project");
  expect(await screen.findByText("Reference unavailable")).toBeTruthy();
  expect(screen.queryByRole("heading", { name: project.title })).toBeNull();
  expect(screen.queryByRole("link", { name: /View project/ })).toBeNull();
  expect(screen.queryByRole("button", { name: "Add to My Designs" })).toBeNull();
});

test("the picker handles an empty Library, failed reads and changing a selection", async () => {
  const { api, user, click } = setup(workspace, [saved]);
  await click("Add a design");
  api.route("GET /api/projects/library", { status: 503 });
  await click("Choose from Library");
  await screen.findByRole("alert");
  api.route("GET /api/projects/library", { body: { projects: [] } });
  await click("Try again");
  await screen.findByText(/No projects available/);
  await click("Cancel");
  api.route("GET /api/projects/library", { body: { projects: [project] } });
  await click("Choose from Library");
  await user.selectOptions(await screen.findByRole("combobox", { name: "Library project" }), project.id);
  api.route(`GET ${detail}/snapshots`, { body: { snapshots: [] } });
  await click("Snapshot");
  await screen.findByText(/No saved choices/);
  api.route(`GET ${detail}/files`, { status: 503 });
  await click("Model");
  await screen.findByRole("alert");
  api.route(`GET ${detail}/files`, { body: files });
  await click("Try again");
  await user.selectOptions(await screen.findByRole("combobox", { name: "Model" }), "clamp");
  await screen.findByRole("region", { name: "Selection" });
  await click("Change");
  await click("Project");
  await screen.findByRole("region", { name: "Selection" });
  await click("Cancel");
  expect(api.sent("POST", path)).toHaveLength(0);
});

test("a different profile cannot see the prior reference or draft on returning to the tab", async () => {
  const { api, user, click } = setup(`${workspace}?add=bracket`);
  await click("Project");
  await user.type(await screen.findByLabelText("Design title"), "Private trial");
  api.route(read, page([], "v1", "grace"));
  api.route("GET /api/projects/library", { body: { projects: [] } });
  fireEvent.focus(window);
  await screen.findByText(/No projects available/);
  expect(screen.queryByDisplayValue("Private trial")).toBeNull();
  expect(screen.queryByText(project.title)).toBeNull();
});
