import { expect, test } from "bun:test";
import { act, fireEvent, screen, within } from "@testing-library/react";
import { detail, history, mesh, openProject, project, scan } from "./directory-fixtures";

const path = `${detail}/snapshots`;
const restore = `${path}/one/restore`;
const release = `${path}/one/release`;
const summary = {
  id: "one",
  name: "Baseline",
  description: null,
  created_by: "Alex",
  created_at: "2026-04-03T13:12:11Z",
  generation: 5,
  release: false,
  file_count: 1,
};
const snapshot = {
  ...summary,
  project_id: project.id,
  title: project.title,
  creator: null,
  source_url: project.source_url,
  license: null,
  models: history.models,
  files: [{ ...mesh, id: "part", kind: "mesh", model_id: "clamp", revision_id: "clip", revision_number: 1 }],
  dependencies: [],
};
const uuid = expect.stringMatching(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
const saved = { ...history, generation: 5 };

async function writer(snapshots: (typeof summary)[] = []) {
  const { user, api } = openProject({ status: 404 }, true, saved);
  api.route(`GET ${path}`, { body: { snapshots } });
  api.route(`GET ${path}/one`, { body: snapshot });
  await user.click(await screen.findByRole("button", { name: "Snapshots" }));
  const section = within(screen.getByRole("region", { name: "Snapshots" }));
  const name = await section.findByRole<HTMLInputElement>("textbox", { name: "Snapshot name" });
  const button = (name: string) => section.getByRole<HTMLButtonElement>("button", { name });
  return { section, user, api, button, name };
}

test("creates a release from the displayed generation, opens it and refreshes retention without scanning", async () => {
  const { section, user, api, button, name } = await writer();
  await section.findByText(/no snapshots/i);
  expect(section.getByText(/latest saved/i).textContent).toMatch(/unsaved/i);
  const create = button("Create snapshot");
  await user.type(name, "  ");
  expect(create.disabled).toBe(true);
  await user.type(name, "Baseline ");
  await user.type(section.getByRole("textbox", { name: "Snapshot notes" }), "  Narrow desk  ");
  await user.click(section.getByRole("checkbox", { name: "Mark as release" }));
  const receipt = { ...summary, description: "Narrow desk", release: true };
  api.route(`POST ${path}`, { status: 201, body: receipt });
  api.route(`GET ${path}/one`, { body: { ...snapshot, ...receipt } });
  const part = { ...history.files[1], revisions: [{ ...mesh, retention: "protected" }] };
  api.route(`GET ${detail}/files`, { body: { ...saved, files: [history.files[0], part] } });
  await user.click(create);
  await section.findByRole("heading", { name: "Baseline" });
  expect(section.getByText("Release")).toBeTruthy();
  expect(section.getByText("Narrow desk")).toBeTruthy();
  expect(section.queryByRole("button", { name: "Mark as release" })).toBeNull();
  expect(api.sent("POST", path)[0].body).toEqual({
    generation: 5,
    request_id: uuid,
    name: "Baseline",
    description: "Narrow desk",
    release: true,
  });
  expect(api.sent("POST", scan)).toHaveLength(0);
  expect(await screen.findByText("Retention preview: Protected")).toBeTruthy();
  expect(name.value).toBe("");
});

test("a name already used in this project asks for a different name before posting", async () => {
  const { user, section, button, api, name } = await writer([summary]);
  await user.type(name, " baseline ");
  expect(section.getByText(/name is already in use/i)).toBeTruthy();
  expect(button("Create snapshot").disabled).toBe(true);
  await user.type(name, "2");
  expect(button("Create snapshot").disabled).toBe(false);
  expect(api.sent("POST", path)).toHaveLength(0);
});

test("a stale generation blocks capture through a failed reload until files are refreshed", async () => {
  const { section, user, api, button, name } = await writer();
  await user.type(name, "Baseline");
  api.route(`POST ${path}`, { status: 409, body: { error: "server internals" } });
  await user.click(button("Create snapshot"));
  expect((await section.findByRole("alert")).textContent).toMatch(/reload/i);
  expect(section.queryByText(/server internals/)).toBeNull();
  expect(button("Create snapshot").disabled).toBe(true);
  api.route(`GET ${detail}/files`, { status: 503 });
  await user.click(button("Reload files"));
  await screen.findByText(/could not refresh project files/i);
  expect(button("Create snapshot").disabled).toBe(true);
  api.route(`GET ${detail}/files`, { body: { ...saved, generation: 8 } });
  api.route(`POST ${path}`, { status: 201, body: { ...summary, generation: 8 } });
  await user.click(button("Reload files"));
  await user.click(button("Create snapshot"));
  await section.findByRole("heading", { name: "Baseline" });
  expect(api.sent("POST", path)[1].body).toEqual({
    generation: 8,
    request_id: uuid,
    name: "Baseline",
    description: null,
    release: false,
  });
});

test("validation permits corrections but an uncertain save replays its request unchanged", async () => {
  const { section, user, api, button, name } = await writer();
  fireEvent.change(name, { target: { value: "a".repeat(101) } });
  expect(button("Create snapshot").disabled).toBe(true);
  fireEvent.change(name, { target: { value: "Draft" } });
  api.route(`POST ${path}`, { status: 422 });
  await user.click(button("Create snapshot"));
  await section.findByRole("alert");
  await user.clear(name);
  await user.type(name, "Baseline");
  api.route(`POST ${path}`, { status: 503 });
  await user.click(button("Create snapshot"));
  await section.findByRole("button", { name: "Retry snapshot" });
  expect(name.disabled).toBe(true);
  api.route(`POST ${path}`, { body: summary });
  await user.click(button("Retry snapshot"));
  await section.findByRole("heading", { name: "Baseline" });
  const [, failed, retry] = api.sent("POST", path);
  expect(retry.body).toEqual(failed.body);
  expect(retry.body).toMatchObject({ request_id: uuid, name: "Baseline" });
});

async function selected() {
  const result = await writer([summary]);
  await result.user.click(await result.section.findByRole("button", { name: "View snapshot Baseline" }));
  await result.section.findByRole("heading", { name: "Baseline" });
  return result;
}

test.each(["restricted", "unknown"])("withhold only restore when its permission is %s", async (restore) => {
  const { section, user, api, button } = await writer([summary]);
  api.route(`GET ${path}/one`, { body: { ...snapshot, zip_export: "unreviewed", restore } });
  await user.click(button("View snapshot Baseline"));
  await section.findByRole("heading", { name: "Baseline" });
  expect(section.queryAllByRole("button", { name: /restore/i }).length).toBe(0);
  const reason = restore === "unknown" ? /restore.*selected file.*clip.obj/i : /restore.*historical dependenc/i;
  expect(section.getByText(reason).textContent).toContain(restore);
  expect(section.getByRole("link", { name: "Download ZIP" })).toBeTruthy();
  expect(button("Mark as release")).toBeTruthy();
});

test("an allowed use outside its scope identifies the affected revision for ZIP and restore", async () => {
  const { section, user, api, button } = await writer([summary]);
  const permissions = { basis: "permission", in_scope: false, uses: { zip_export: "allowed", restore: "allowed" } };
  const files = [{ ...snapshot.files[0], permissions }];
  api.route(`GET ${path}/one`, { body: { ...snapshot, files, zip_export: "unknown", restore: "unknown" } });
  await user.click(button("View snapshot Baseline"));
  await section.findByRole("heading", { name: "Baseline" });
  expect(section.getByText(/restore.*unknown.*clip.obj, revision 1/i)).toBeTruthy();
  expect(section.getByText(/ZIP export.*unknown.*clip.obj, revision 1/i)).toBeTruthy();
});

test("an undecided use identifies the selected revision without blocking an allowed ZIP", async () => {
  const { section, user, api, button } = await writer([summary]);
  const permissions = { basis: "permission", uses: { zip_export: "allowed" } };
  const files = [{ ...snapshot.files[0], permissions }];
  api.route(`GET ${path}/one`, { body: { ...snapshot, files, zip_export: "allowed", restore: "unknown" } });
  await user.click(button("View snapshot Baseline"));
  await section.findByRole("heading", { name: "Baseline" });
  expect(section.getByText(/restore.*unknown.*clip.obj, revision 1/i)).toBeTruthy();
  expect(section.getByRole("link", { name: "Download ZIP" })).toBeTruthy();
});

test("unknown ZIP permission still permits an unreviewed legacy restore", async () => {
  const { section, user, api, button } = await writer([summary]);
  api.route(`GET ${path}/one`, { body: { ...snapshot, zip_export: "unknown", restore: "unreviewed" } });
  await user.click(button("View snapshot Baseline"));
  await section.findByRole("heading", { name: "Baseline" });
  expect(section.queryAllByRole("link", { name: "Download ZIP" }).length).toBe(0);
  expect(section.getByText(/ZIP export.*unknown.*selected file.*clip.obj/i)).toBeTruthy();
  await user.click(button("Restore as new project"));
  expect(button("Confirm restore")).toBeTruthy();
});

test("only a matching release receipt replaces the one-way action with a release badge", async () => {
  const { section, user, api, button } = await selected();
  expect(section.getAllByText(/does not publish/i).length).toBeGreaterThan(0);
  api.route(`PUT ${release}`, { body: { ...summary, id: "wrong", release: true } });
  await user.click(button("Mark as release"));
  await section.findByRole("alert");
  expect(section.queryByText("Release")).toBeNull();
  api.route(`PUT ${release}`, { body: { ...summary, release: true } });
  await user.click(button("Mark as release"));
  await section.findByText("Release");
  expect(section.queryByRole("button", { name: "Mark as release" })).toBeNull();
  expect(api.sent("PUT", release)[0].body).toEqual({});
});

test("restore requires a title and confirmation, replays a lost result and opens only the new project", async () => {
  const { section, user, api, button } = await selected();
  await user.click(button("Restore as new project"));
  expect(section.getByText(/new private project/i).textContent).toContain("Workshop Library");
  const title = section.getByRole<HTMLInputElement>("textbox", { name: "New project title" });
  expect(button("Confirm restore").disabled).toBe(true);
  await user.type(title, "  Desk copy  ");
  expect(api.sent("POST", restore)).toHaveLength(0);
  api.route(`POST ${restore}`, () => Promise.reject(new Error("lost")));
  await user.click(button("Confirm restore"));
  await section.findByRole("button", { name: "Retry restore" });
  expect(title.disabled).toBe(true);
  const toggle = screen.getByRole("button", { name: "Snapshots" });
  await user.click(toggle);
  await user.click(toggle);
  await user.click(await section.findByRole("button", { name: "View snapshot Baseline" }));
  api.route(`POST ${restore}`, { body: { project_id: "copy" } });
  await user.click(await section.findByRole("button", { name: "Retry restore" }));
  const link = await section.findByRole("link", { name: "Open restored project" });
  const [attempt, retry] = api.sent("POST", restore);
  expect(attempt.body).toEqual({ request_id: uuid, title: "Desk copy", location_revision: "1" });
  expect(retry.body).toEqual(attempt.body);
  expect(link.getAttribute("href")).toBe("/projects/library/copy");
  api.route("GET /api/projects/library/copy", { body: { ...project, id: "copy", title: "Desk copy" } });
  await user.click(link);
  expect(await screen.findByRole("heading", { name: "Desk copy" })).toBeTruthy();
});

test("restore rejects a source-project receipt and requires a reload after a location conflict", async () => {
  const { section, user, api, button } = await selected();
  await user.click(button("Restore as new project"));
  await user.type(section.getByRole("textbox", { name: "New project title" }), "Desk copy");
  api.route(`POST ${restore}`, { body: { project_id: project.id } });
  await user.click(button("Confirm restore"));
  await section.findByRole("alert");
  expect(section.queryByRole("link", { name: "Open restored project" })).toBeNull();
  api.route(`POST ${restore}`, { status: 409 });
  await user.click(button("Retry restore"));
  await section.findByRole("button", { name: "Reload project" });
  expect(button("Confirm restore").disabled).toBe(true);
  api.route(`GET ${detail}`, { body: { ...project, location_revision: "2", location_name: "Archive" } });
  await user.click(button("Reload project"));
  expect(await screen.findByText("Archive")).toBeTruthy();
});

test("collapsing during a restore preserves the success link instead of offering a duplicate", async () => {
  const { section, user, api, button } = await selected();
  await user.click(button("Restore as new project"));
  await user.type(section.getByRole("textbox", { name: "New project title" }), "Another copy");
  const response = Promise.withResolvers<{ status: number; body: { project_id: string } }>();
  api.route(`POST ${restore}`, () => response.promise);
  await user.click(button("Confirm restore"));
  await section.findByText("Saving…");
  const toggle = screen.getByRole("button", { name: "Snapshots" });
  await user.click(toggle);
  await act(async () => response.resolve({ status: 201, body: { project_id: "new" } }));
  await user.click(toggle);
  await user.click(await section.findByRole("button", { name: "View snapshot Baseline" }));
  const link = await section.findByRole("link", { name: "Open restored project" });
  expect(link.getAttribute("href")).toBe("/projects/library/new");
  expect(section.queryByRole("button", { name: "Confirm restore" })).toBeNull();
  await user.click(button("Restore another copy"));
  expect(section.getByRole<HTMLInputElement>("textbox", { name: "New project title" }).value).toBe("");
  expect(button("Confirm restore").disabled).toBe(true);
});

test("a detail for the wrong project cannot offer downloads or restore", async () => {
  const { user, api, section } = await writer([summary]);
  api.route(`GET ${path}/one`, { body: { ...snapshot, project_id: "other" } });
  await user.click(await section.findByRole("button", { name: "View snapshot Baseline" }));
  await section.findByRole("alert");
  expect(section.queryByRole("button", { name: "Restore as new project" })).toBeNull();
  expect(section.queryByRole("link", { name: "Download ZIP" })).toBeNull();
});

test("a partial receipt is uncertain, and a retry can return an already promoted snapshot", async () => {
  const { section, user, api, button, name } = await writer();
  await user.type(name, "Baseline");
  api.route(`POST ${path}`, { status: 201, body: { ...summary, created_by: undefined } });
  await user.click(button("Create snapshot"));
  await section.findByRole("button", { name: "Retry snapshot" });
  api.route(`POST ${path}`, { body: { ...summary, release: true } });
  api.route(`GET ${path}/one`, { body: { ...snapshot, release: true } });
  await user.click(button("Retry snapshot"));
  await section.findByRole("heading", { name: "Baseline" });
  expect(section.getByText("Release")).toBeTruthy();
});
