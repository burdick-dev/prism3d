import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import {
  alertCode,
  cleanup,
  click,
  clickCard,
  input,
  library,
  post,
  put,
  queue,
  read,
  requestAt,
  select,
} from "./fixture";
import {
  files,
  filesRead,
  handoff,
  href,
  mesh,
  project,
  projectRead,
  revision,
  saved,
  setupReference,
  snapshotsRead,
  target,
} from "./references-fixture";

const exactHref = `${href}#revision-clip`;
const exactSelection = "Clamp · clip.obj, revision 1 · 2 kB";

afterEach(cleanup);

async function pick(label: string, id: string) {
  await click(label);
  await screen.findByRole("combobox", { name: label });
  select(label, id);
}

async function openProject() {
  return screen.findByRole("link", { name: "Open project" });
}

async function resume() {
  await clickCard(saved.details.title);
  await openProject();
}

test("Library handoff saves the chosen older revision and offers that exact return link", async () => {
  const api = setupReference({ address: handoff });
  const view = await screen.findByRole("link", { name: "View project" });
  expect(view.getAttribute("href")).toBe(href);
  expect(view.getAttribute("target")).toBe("_blank");
  await pick("File revision", mesh.id);
  const preview = within(await screen.findByRole("region", { name: "Selection" }));
  expect(preview.getByRole("paragraph").textContent).toBe(exactSelection);
  expect(api.sent("POST")).toEqual([]);
  input("Design title", saved.details.title);
  input("Private note", "Try PETG");
  api.route(post, { status: 201, body: { id: saved.id } });
  api.route(read, queue([saved], "v2"));
  await click("Add to My Designs");
  await screen.findByRole("heading", { name: "Linked to My Designs" });
  const created = requestAt(api.sent("POST"));
  expect(created.body).toEqual({ request_id: expect.any(String), details: saved.details, target: revision });
  expect(created.headers.get("X-Prism3D-Design-Scope")).toBe("ada");
  expect(window.location.search).toBe("");
  expect((await openProject()).getAttribute("href")).toBe(exactHref);
  await click("My Designs");
  await clickCard(saved.details.title);
  expect((await openProject()).getAttribute("href")).toBe(exactHref);
});

test("a Workspace return point restores focus only after the referenced project is verified", async () => {
  const api = setupReference({
    items: [saved],
    history: { design: "visit" },
    point: { trigger: "design:experiment", top: 0, filter: "" },
  });
  const open = await openProject();
  expect(open.getAttribute("href")).toBe(exactHref);
  expect(document.activeElement).toBe(open);
  api.route(projectRead, { status: 404 });
  fireEvent.focus(window);
  await screen.findByRole("heading", { name: "Reference unavailable" });
  expect(screen.queryByRole("link", { name: "Open project" })).toBeNull();
});

test("cancelling a direct Library handoff clears the action without creating work", async () => {
  const api = setupReference({ address: handoff });
  await click("Cancel");
  await screen.findByRole("button", { name: "Add a design" });
  expect(window.location.pathname + window.location.search).toBe("/workspace");
  expect(api.sent("POST")).toEqual([]);
});

test("a revoked set-aside reference cannot be resumed and can still be revised", async () => {
  const api = setupReference({ items: [{ ...saved, status: "set_aside" }] });
  api.route(projectRead, { status: 404 });
  await clickCard(saved.details.title, "View details");
  await screen.findByRole("heading", { name: "Reference unavailable" });
  expect(screen.queryByRole("button", { name: "Resume" })).toBeNull();
  await click("Change reference");
  await click("Cancel");
  await screen.findByRole("heading", { name: "Reference unavailable" });
  expect(screen.queryByRole("link", { name: "Open project" })).toBeNull();
});

test("a failed exact reference read can retry without falling back to the project", async () => {
  const api = setupReference({ items: [saved] });
  api.route(filesRead, { status: 503 });
  await clickCard(saved.details.title);
  expect(await alertCode()).toBe("reference-read");
  expect(screen.queryByRole("link", { name: "Open project" })).toBeNull();
  api.route(filesRead, { body: files });
  await click("Try again");
  expect((await openProject()).getAttribute("href")).toBe(exactHref);
});

test("a denied file list conceals the Library option, attribution and link", async () => {
  const api = setupReference({ address: handoff });
  api.route(filesRead, { status: 403 });
  await click("File revision");
  expect(await alertCode()).toBe("reference-unavailable");
  expect(screen.queryByRole("heading", { name: project.title })).toBeNull();
  expect(screen.queryByRole("link", { name: "View project" })).toBeNull();
  expect(screen.queryByRole("combobox", { name: "Library project" })).toBeNull();
  api.route(library, { body: { projects: [{ ...project, id: "another", title: "Another project" }] } });
  await click("Choose another project");
  await screen.findByRole("option", { name: "Another project · another" });
  expect(screen.getByRole<HTMLSelectElement>("combobox", { name: "Library project" }).value).toBe("");
});

test("a failed relink cannot overwrite a concurrent change to the queue", async () => {
  const api = setupReference({ items: [saved] });
  await resume();
  await click("Change reference");
  await click("Project");
  api.route(put, { status: 503 });
  await click("Save reference");
  expect(await alertCode()).toBe("design-write-503");
  api.route(read, queue([{ ...saved, target: null }], "changed"));
  fireEvent.focus(window);
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-error")).toBe("designs-changed"));
  expect(screen.queryByRole("button", { name: "Save reference" })).toBeNull();
});

test("the picker safely retries a second experiment on the same project", async () => {
  const api = setupReference({ items: [saved] });
  await click("Add a design");
  await click("Choose from Library");
  await screen.findByRole("combobox", { name: "Library project" });
  select("Library project", project.id);
  await click("Project");
  await screen.findByRole("textbox", { name: "Design title" });
  input("Design title", "Shorter jaws");
  api.route(post, { status: 503 });
  await click("Add to My Designs");
  expect(await alertCode()).toBe("design-write-503");
  const other = { ...saved, id: "another", target, details: { ...saved.details, title: "Shorter jaws", notes: null } };
  api.route(post, { body: { id: other.id } });
  api.route(read, queue([saved, other], "v2"));
  await click("Retry save");
  await click("My Designs");
  await screen.findByRole("article", { name: "Shorter jaws" });
  expect(screen.getByRole("article", { name: saved.details.title })).toBeInstanceOf(HTMLElement);
  expect(requestAt(api.sent("POST"), 1).body).toEqual(requestAt(api.sent("POST")).body);
});

test("an idea can link to a model and later select a frozen snapshot without replacing its notes", async () => {
  const api = setupReference({ items: [{ ...saved, target: null }] });
  await clickCard(saved.details.title);
  await click("Link to Library");
  await screen.findByRole("combobox", { name: "Library project" });
  select("Library project", project.id);
  await pick("Model", "clamp");
  const model = { ...target, model_id: "clamp" };
  api.route(read, queue([{ ...saved, target: model }], "v2"));
  await click("Save reference");
  expect((await openProject()).getAttribute("href")).toBe(`${href}#model-clamp`);
  await click("Change reference");
  await pick("Snapshot", "fit");
  const preview = within(await screen.findByRole("region", { name: "Selection" }));
  expect(preview.getByRole("paragraph").textContent).toBe("Test fit · clip.obj, revision 1");
  const snapshot = { ...target, snapshot_id: "fit" };
  api.route(put, { body: { revision: "v3" } });
  api.route(read, queue([{ ...saved, target: snapshot }], "v3"));
  await click("Save reference");
  expect((await openProject()).getAttribute("href")).toBe(`${href}#snapshot-fit`);
  expect(api.sent("PUT").map(({ body }) => body)).toEqual([
    { revision: "v1", change: { action: "link", id: saved.id, target: model } },
    { revision: "v2", change: { action: "link", id: saved.id, target: snapshot } },
  ]);
});

test("a second resume hides cached Library details during a delayed denial", async () => {
  const api = setupReference({ items: [saved] });
  await resume();
  await click("Back to My Designs");
  const delayed = Promise.withResolvers<{ status: number }>();
  const started = Promise.withResolvers<void>();
  api.route(projectRead, () => {
    started.resolve();
    return delayed.promise;
  });
  await clickCard(saved.details.title);
  await started.promise;
  expect(screen.queryByRole("heading", { name: project.title })).toBeNull();
  expect(screen.queryByRole("link", { name: "Open project" })).toBeNull();
  delayed.resolve({ status: 404 });
  await screen.findByRole("heading", { name: "Reference unavailable" });
  expect(screen.queryByRole("region", { name: "Selection" })).toBeNull();
});

test("resume obtains the currently selected exact revision from the personal service", async () => {
  const api = setupReference({ items: [saved] });
  await screen.findByRole("article", { name: saved.details.title });
  api.route(read, queue([{ ...saved, target: { ...target, revision_id: "new-save" } }], "changed"));
  await clickCard(saved.details.title);
  const open = await openProject();
  expect(open.getAttribute("href")).toBe(`${href}#revision-new-save`);
  expect(document.activeElement?.contains(open)).toBe(true);
});

test("resume discards the previous profile without waiting for a window focus event", async () => {
  const api = setupReference({ items: [saved] });
  await screen.findByRole("article", { name: saved.details.title });
  api.route(read, queue([], "v1", "grace"));
  await clickCard(saved.details.title);
  await screen.findByRole("heading", { name: "What would you like to make?" });
  expect(screen.queryByRole("link", { name: "Open project" })).toBeNull();
  expect(api.scopes).toEqual(["ada", "grace"]);
});

test("focus rechecks the exact reference even when the personal revision is unchanged", async () => {
  const api = setupReference({ items: [saved] });
  await resume();
  api.route(projectRead, { status: 403 });
  fireEvent.focus(window);
  await screen.findByRole("heading", { name: "Reference unavailable" });
  expect(screen.queryByRole("heading", { name: project.title })).toBeNull();
  expect(screen.queryByRole("link", { name: "Open project" })).toBeNull();
});

test("a temporary access check failure neither unlocks a retry nor loses the private title", async () => {
  const api = setupReference({ address: handoff });
  await click("Project");
  await screen.findByRole("textbox", { name: "Design title" });
  input("Design title", "Trial");
  fireEvent.focus(window);
  expect((await screen.findByRole<HTMLInputElement>("textbox", { name: "Design title" })).value).toBe("Trial");
  api.route(post, { status: 503 });
  await click("Add to My Designs");
  await screen.findByRole("button", { name: "Retry save" });
  api.route(projectRead, { status: 503 });
  fireEvent.focus(window);
  await screen.findByRole("button", { name: "Try again" });
  expect(screen.getByRole("button", { name: "Change" })).toHaveProperty("disabled", true);
  api.route(projectRead, { body: project });
  await click("Try again");
  expect((await screen.findByRole<HTMLInputElement>("textbox", { name: "Design title" })).value).toBe("Trial");
  await click("Cancel");
  await screen.findByRole("button", { name: "Add a design" });
  expect(window.location.search).toBe("");
});

test("a denied preview suppresses the project rather than offering a less specific reference", async () => {
  const api = setupReference({ address: handoff });
  api.route(projectRead, { status: 404 });
  await click("Project");
  expect(await alertCode()).toBe("reference-unavailable");
  expect(screen.queryByRole("heading", { name: project.title })).toBeNull();
  expect(screen.queryByRole("link", { name: "View project" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Add to My Designs" })).toBeNull();
});

test("the picker recovers from failed reads and can change selections", async () => {
  const api = setupReference({ items: [saved] });
  await click("Add a design");
  api.route(library, { status: 503 });
  await click("Choose from Library");
  expect(await alertCode()).toBe("reference-read");
  api.route(library, { body: { projects: [] } });
  await click("Try again");
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  expect(screen.queryByRole("combobox", { name: "Library project" })).toBeNull();
  await click("Cancel");
  api.route(library, { body: { projects: [project] } });
  await click("Choose from Library");
  await screen.findByRole("combobox", { name: "Library project" });
  select("Library project", project.id);
  api.route(snapshotsRead, { body: { snapshots: [] } });
  await click("Snapshot");
  await screen.findByText("No saved choices of this kind.");
  api.route(filesRead, { status: 503 });
  await click("Model");
  expect(await alertCode()).toBe("reference-read");
  api.route(filesRead, { body: files });
  await click("Try again");
  await screen.findByRole("combobox", { name: "Model" });
  select("Model", "clamp");
  await screen.findByRole("region", { name: "Selection" });
  await click("Change");
  await click("Project");
  await screen.findByRole("region", { name: "Selection" });
  await click("Cancel");
  expect(api.sent("POST")).toEqual([]);
});

test("a different personal scope cannot see the previous draft or Library details upon return", async () => {
  const api = setupReference({ address: handoff });
  await click("Project");
  await screen.findByRole("textbox", { name: "Design title" });
  input("Design title", "Private trial");
  api.route(read, queue([], "v1", "grace"));
  api.route(library, { body: { projects: [] } });
  fireEvent.focus(window);
  await screen.findByText("No projects available. Save a project in Library first.");
  expect(screen.queryByRole("textbox", { name: "Design title" })).toBeNull();
  expect(screen.queryByRole("heading", { name: project.title })).toBeNull();
});
