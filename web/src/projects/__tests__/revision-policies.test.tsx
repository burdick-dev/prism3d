import { expect, test } from "bun:test";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { ProjectsSettings } from "../../settings/projects/section";
import { ProjectsApp } from "../app";
import { detail, history, mesh, openProject, ready, scan } from "./directory-fixtures";
import { archive, settings, settingsPath, storagePath, workshop } from "./fixtures";

const workshopPath = "/api/projects/revision-policies";
const locationPath = `${workshopPath}/locations/nas`;
const projectPath = `${detail}/revision-policies`;
const kinds = ["source", "exchange", "mesh", "print", "sliced", "document", "image", "other"];
const manual = { capture: "manual", minutes: 30, retention: "all", amount: 10, presentation: "individual" };
const scheduled = { ...manual, capture: "scheduled", minutes: 45, retention: "days", amount: 7 };
const button = { name: "Revision policies" };
const save = { name: "Save policy" };
const reset = { name: "Reset policy" };
const reload = { name: "Reload policies" };

function policies(revision: string, source = "default", policy = manual, kind = "source") {
  const defaults = Object.fromEntries(kinds.map((key) => [key, { source: "default", policy: manual }]));
  return { revision, policies: { ...defaults, [kind]: { source, policy } } };
}

async function openEditor(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole("button", button));
  const form = within(await screen.findByRole("form", button));
  await form.findByRole("combobox", { name: "Capture" });
  const select = (name: string) => form.getByRole<HTMLSelectElement>("combobox", { name });
  const choose = (name: string, value: string) => user.selectOptions(select(name), value);
  const number = (name: string) => form.getByRole<HTMLInputElement>("spinbutton", { name });
  async function enter(name: string, value: string) {
    await user.clear(number(name));
    await user.type(number(name), value);
  }
  return { form, select, choose, enter, number, submit: form.getByRole<HTMLButtonElement>("button", save) };
}

test("Settings loads on demand and saves and resets just the selected kind at workshop scope", async () => {
  const user = userEvent.setup();
  const locations = [workshop, archive].map((location) => ({ ...location, in_use: true, external: null, root: null }));
  const api = fakeApi({
    [`GET ${storagePath}`]: { body: { revision: "1", roots: [], can_add_s3: false, locations } },
    [`GET ${settingsPath}`]: { body: settings },
    [`GET ${workshopPath}`]: { body: policies("initial") },
  });
  render(<ProjectsSettings />);
  await screen.findByRole("region", { name: "Storage locations" });
  expect(api.sent("GET", workshopPath)).toHaveLength(0);
  const { form, submit, choose, enter, select } = await openEditor(user);
  expect(form.getByText(/inherited from.*default/i)).toBeTruthy();
  expect(form.getByRole<HTMLButtonElement>("button", reset).disabled).toBe(true);
  expect(
    within(select("File kind"))
      .getAllByRole<HTMLOptionElement>("option")
      .map(({ value }) => value),
  ).toEqual(kinds);
  expect(within(select("Policy scope")).getByRole("option", { name: archive.name })).toBeTruthy();
  await choose("File kind", "mesh");
  await choose("Capture", "scheduled");
  await enter("Minutes", "45");
  await choose("Retention", "days");
  await enter("Amount", "7");
  api.route(`PUT ${workshopPath}`, { body: policies("updated", "workshop", scheduled, "mesh") });
  await user.click(submit);
  expect(await form.findByText(/policy saved/i)).toBeTruthy();
  const [request] = api.sent("PUT", workshopPath);
  expect(request.headers.get("Content-Type")).toBe("application/json");
  expect(request.body).toEqual({ revision: "initial", kind: "mesh", policy: scheduled });
  expect(select("File kind").value).toBe("mesh");
  api.route(`PUT ${workshopPath}`, { body: policies("cleared") });
  await user.click(form.getByRole("button", reset));
  expect(await form.findByText(/inherited from.*default/i)).toBeTruthy();
  expect(select("Capture").value).toBe("manual");
  expect(api.sent("PUT", workshopPath)[1].body).toEqual({ revision: "updated", kind: "mesh", policy: null });
  await user.click(screen.getByRole("button", button));
  expect(screen.queryByRole("form", button)).toBeNull();
});

test("Settings waits for the initial storage read before opening revision policies", async () => {
  const body = { revision: "1", roots: [], can_add_s3: false, locations: [] };
  let finish = () => {};
  const pending = new Promise<{ body: typeof body }>((resolve) => {
    finish = () => resolve({ body });
  });
  fakeApi({
    [`GET ${storagePath}`]: () => pending,
    [`GET ${settingsPath}`]: { body: settings },
    [`GET ${workshopPath}`]: { body: policies("initial") },
  });
  render(<ProjectsSettings />);
  expect(await screen.findByText("Loading storage settings…")).toBeTruthy();
  expect(Boolean(screen.queryByRole("button", button))).toBe(false);
  finish();
  expect((await openEditor(userEvent.setup())).select("Capture").value).toBe("manual");
});

test("Library can override an inherited workshop policy for a named location without the Settings app", async () => {
  window.history.replaceState(null, "", "/projects/library");
  const user = userEvent.setup();
  const api = fakeApi({
    "GET /api/projects/library": { body: { storage_configured: true, projects: [] } },
    [`GET ${storagePath}`]: { body: { locations: [workshop, archive] } },
    [`GET ${workshopPath}`]: { body: policies("initial") },
    [`GET ${locationPath}`]: { body: policies("nas", "workshop", scheduled) },
  });
  render(<ProjectsApp />);
  await screen.findByText("No saved projects yet");
  expect(api.sent("GET", storagePath)).toHaveLength(0);
  const { form, choose, number } = await openEditor(user);
  await choose("Policy scope", archive.name);
  expect(await form.findByText(/inherited from.*workshop/i)).toBeTruthy();
  expect(number("Minutes").value).toBe("45");
  await choose("Capture", "session");
  await choose("Retention", "progressive");
  await choose("History display", "sessions");
  expect(form.getByRole("spinbutton", { name: "Minutes", description: /quiet period.*gap/i })).toBeTruthy();
  expect(form.getByText(/UTC day.*30 days.*UTC month/i)).toBeTruthy();
  expect(form.getByText(/nothing is deleted/i)).toBeTruthy();
  const policy = { ...scheduled, capture: "session", presentation: "sessions", retention: "progressive" };
  api.route(`PUT ${locationPath}`, { body: policies("changed", "location", policy) });
  await user.click(form.getByRole("button", save));
  expect(await form.findByText(/policy saved/i)).toBeTruthy();
  expect(api.sent("PUT", locationPath)[0].body).toEqual({ revision: "nas", kind: "source", policy });
  await choose("Policy scope", "Workshop");
  expect(await form.findByText(/inherited from.*default/i)).toBeTruthy();
});

test("saving a project override refreshes the retention preview and the open writer's scan", async () => {
  const { api, user } = openProject({ body: ready });
  const binding = { generation: 5, location_revision: "1" };
  api.route(`POST ${scan}`, { body: { ...binding, changes: [] } });
  api.route(`GET ${projectPath}`, { body: policies("base", "location", manual, "mesh") });
  await screen.findByText("No external changes.");
  expect(api.sent("GET", projectPath)).toHaveLength(0);
  const { form, submit, choose, enter } = await openEditor(user);
  expect(form.queryByRole("combobox", { name: "Policy scope" })).toBeNull();
  await choose("File kind", "mesh");
  expect(form.getByText(/inherited from.*location/i)).toBeTruthy();
  await choose("Capture", "every");
  await choose("History display", "sessions");
  await enter("Minutes", "15");
  await choose("Retention", "last");
  await enter("Amount", "2");
  const policy = { capture: "every", presentation: "sessions", minutes: 15, retention: "last", amount: 2 };
  api.route(`PUT ${projectPath}`, { body: policies("saved", "project", policy, "mesh") });
  const file = { ...history.files[1], revisions: [{ ...mesh, retention: "kept" }] };
  api.route(`GET ${detail}/files`, { body: { ...history, files: [history.files[0], file] } });
  const added = {
    kind: "new",
    path: "support.txt",
    previous_path: null,
    file_id: null,
    revision_id: null,
    revision_number: null,
    model_id: null,
    size: 15,
    sha256: "a".repeat(64),
  };
  api.route(`POST ${scan}`, { body: { ...binding, changes: [added] } });
  await user.click(submit);
  expect(await screen.findByText("Retention preview: Kept")).toBeTruthy();
  expect(await screen.findByText(added.path)).toBeTruthy();
  expect(api.sent("PUT", projectPath)[0].body).toEqual({ revision: "base", kind: "mesh", policy });
});

test("a slow first history read cannot replace the preview after a policy change", async () => {
  const { api, user } = openProject({ status: 404 });
  const old = Promise.withResolvers<{ body: unknown }>();
  api.route(`GET ${detail}/files`, () => old.promise);
  api.route(`GET ${projectPath}`, { body: policies("base", "location") });
  const { submit, form, choose } = await openEditor(user);
  await choose("File kind", "mesh");
  await choose("Retention", "last");
  expect(screen.getByText("Loading project files…")).toBeTruthy();
  const file = { ...history.files[1], revisions: [{ ...mesh, retention: "protected" }] };
  api.route(`GET ${detail}/files`, { body: { ...history, files: [history.files[0], file] } });
  api.route(`PUT ${projectPath}`, { body: policies("new", "project", { ...manual, retention: "last" }, "mesh") });
  await user.click(submit);
  await form.findByText(/policy saved/i);
  old.resolve({ body: history });
  expect(await screen.findByText("Retention preview: Protected")).toBeTruthy();
});

test("invalid numbers block submission and a rejected policy remains editable", async () => {
  const { api, user } = openProject({ status: 404 });
  api.route(`GET ${projectPath}`, { body: policies("base", "project", scheduled) });
  const { form, submit, enter, number } = await openEditor(user);
  for (const value of ["0", "1441", "1.5"]) {
    await enter("Minutes", value);
    expect(number("Minutes").value).toBe(value);
    expect(number("Minutes").getAttribute("aria-invalid")).toBe("true");
    expect(form.getByRole("alert").textContent).toMatch(/1.*1440/);
    expect(submit.disabled).toBe(true);
  }
  await enter("Minutes", "1440");
  await enter("Amount", "10001");
  expect(number("Minutes").getAttribute("aria-invalid")).toBe("false");
  expect(number("Amount").getAttribute("aria-invalid")).toBe("true");
  expect(form.getByRole("alert").textContent).toMatch(/1.*10000/);
  expect(submit.disabled).toBe(true);
  await enter("Amount", "10000");
  api.route(`PUT ${projectPath}`, { status: 422, body: { error: "raw error" } });
  await user.click(submit);
  expect((await form.findByRole("alert")).textContent).toMatch(/check/i);
  expect(number("Amount").value).toBe("10000");
  expect(submit.disabled).toBe(false);
  expect(screen.queryByText("raw error")).toBeNull();
});

test("hiding invalid values restores valid defaults without blocking a manual policy", async () => {
  const { api, user } = openProject({ status: 404 });
  api.route(`GET ${projectPath}`, { body: policies("base", "location", scheduled) });
  const { choose, form, submit, enter } = await openEditor(user);
  await enter("Minutes", "1441");
  await enter("Amount", "0");
  await choose("Capture", "manual");
  await choose("Retention", "all");
  expect(form.queryByRole("spinbutton")).toBeNull();
  api.route(`PUT ${projectPath}`, { body: policies("saved", "project") });
  await user.click(submit);
  expect(await form.findByText(/policy saved/i)).toBeTruthy();
  expect(api.sent("PUT", projectPath)[0].body).toEqual({ revision: "base", kind: "source", policy: manual });
});

test("a stale save cannot overwrite another writer's edits; reload obtains the new revision before reset", async () => {
  const { api, user } = openProject({ status: 404 });
  api.route(`GET ${projectPath}`, { body: policies("old") });
  api.route(`PUT ${projectPath}`, { status: 409 });
  const { form, submit, choose, select } = await openEditor(user);
  await choose("Capture", "every");
  await user.click(submit);
  expect((await form.findByRole("alert")).textContent).toMatch(/changed.*reload/i);
  expect(select("Capture").value).toBe("every");
  expect(submit.disabled).toBe(true);
  api.route(`GET ${projectPath}`, { body: policies("current", "project", scheduled) });
  await user.click(form.getByRole("button", reload));
  await form.findByRole("spinbutton", { name: "Minutes" });
  expect(select("Capture").value).toBe("scheduled");
  api.route(`PUT ${projectPath}`, { body: policies("new", "workshop") });
  await user.click(form.getByRole("button", reset));
  expect(await form.findByText(/inherited from.*workshop/i)).toBeTruthy();
  expect(api.sent("PUT", projectPath)[1].body).toEqual({ revision: "current", kind: "source", policy: null });
});

test("an incomplete read can be retried and a malformed write reply never reports success", async () => {
  const { api, user } = openProject({ status: 404 });
  api.route(`GET ${projectPath}`, { body: { revision: "incomplete", policies: {} } });
  await user.click(await screen.findByRole("button", button));
  const form = within(await screen.findByRole("form", button));
  expect((await form.findByRole("alert")).textContent).toMatch(/load/i);
  api.route(`GET ${projectPath}`, { body: policies("current", "project", scheduled) });
  await user.click(form.getByRole("button", reload));
  api.route(`PUT ${projectPath}`, { body: { revision: "invalid" } });
  await user.click(await form.findByRole("button", reset));
  expect((await form.findByRole("alert")).textContent).toMatch(/could not/i);
  expect(form.queryByText(/policy saved/i)).toBeNull();
});

test("a pending save keeps its target and cannot be submitted twice", async () => {
  const { api, user } = openProject({ status: 404 });
  const pending = Promise.withResolvers<{ body: unknown }>();
  api.route(`GET ${projectPath}`, { body: policies("current", "project", manual) });
  api.route(`PUT ${projectPath}`, () => pending.promise);
  const { form, submit, choose, select } = await openEditor(user);
  await choose("Capture", "scheduled");
  const editor = screen.getByRole("form", button);
  act(() => {
    fireEvent.submit(editor);
    fireEvent.submit(editor);
  });
  expect((await form.findByRole("status")).textContent).toMatch(/saving/i);
  expect(select("File kind").disabled).toBe(true);
  expect(submit.disabled).toBe(true);
  expect(form.getByRole<HTMLButtonElement>("button", reset).disabled).toBe(true);
  expect(api.sent("PUT", projectPath)).toHaveLength(1);
  pending.resolve({ body: policies("saved", "project", { ...manual, capture: "scheduled" }) });
  expect(await form.findByText(/policy saved/i)).toBeTruthy();
});

test("reopening during a save keeps the new draft bound to the version it actually read", async () => {
  const { api, user } = openProject({ status: 404 });
  const pending = Promise.withResolvers<{ body: unknown }>();
  api.route(`GET ${projectPath}`, { body: policies("base") });
  api.route(`PUT ${projectPath}`, () => pending.promise);
  const initial = await openEditor(user);
  await initial.choose("Capture", "every");
  await user.click(initial.submit);
  await initial.form.findByText(/saving/i);
  await user.click(screen.getByRole("button", button));
  const next = await openEditor(user);
  await next.choose("Retention", "progressive");
  const file = { ...history.files[1], revisions: [{ ...mesh, retention: "protected" }] };
  api.route(`GET ${detail}/files`, { body: { ...history, files: [history.files[0], file] } });
  pending.resolve({ body: policies("conflicting", "project", { ...manual, capture: "every" }) });
  await screen.findByText("Retention preview: Protected");
  api.route(`PUT ${projectPath}`, { status: 409 });
  await user.click(next.submit);
  await next.form.findByRole("alert");
  expect(api.sent("PUT", projectPath)[1].body).toMatchObject({ revision: "base" });
});
