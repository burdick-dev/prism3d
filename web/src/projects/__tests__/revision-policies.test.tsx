import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, fireEvent, render, screen, within } from "../../__tests__/as-admin";
import { render as member } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems, nth } from "../../__tests__/items";
import { ProjectsSettings } from "../../settings/projects/section";
import { ProjectsApp } from "../app";
import { detail, openProject, project, ready, scan } from "./directory-fixtures";
import { archive, settings, settingsPath, storageSettingsPath as storagePath, workshop } from "./fixtures";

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

function openSettings(projects = [project]) {
  const user = userEvent.setup();
  const api = fakeApi({
    [`GET ${storagePath}`]: {
      body: {
        revision: "1",
        roots: [],
        can_add_s3: false,
        locations: [workshop, archive].map((location) => ({ ...location, in_use: true, external: null, root: null })),
      },
    },
    [`GET ${settingsPath}`]: { body: settings },
    [`GET ${workshopPath}`]: { body: policies("initial") },
    "GET /api/projects/library": { body: { storage_configured: true, projects } },
  });
  render(<ProjectsSettings />);
  return { api, user };
}

const readOnly = { ...project, id: "read-only", title: "Read-only model", can_move: false };

test("Members configure writable projects without fetching workshop settings or policies", async () => {
  const api = fakeApi({
    [`GET ${settingsPath}`]: { body: settings },
    "GET /api/projects/library": { body: { storage_configured: true, projects: [project, readOnly] } },
  });
  member(<ProjectsSettings />);
  expect(screen.getByText("Changes apply to the selected project, not just your profile.")).toBeTruthy();
  await userEvent.setup().click(await screen.findByRole("button", button));
  const form = within(await screen.findByRole("form", button));
  expect(await form.findByRole("option", { name: /Desk bracket/ })).toBeTruthy();
  expect(form.queryByRole("option", { name: /Read-only model/ })).toBeNull();
  expect(form.queryByRole("combobox", { name: "Policy scope" })).toBeNull();
  for (const path of [storagePath, workshopPath]) expect(api.sent("GET", path)).toHaveLength(0);
});

test("Settings lets a writer choose a project and identifies its inherited source before saving", async () => {
  // A move can make the Library's location name stale before the policy snapshot is read.
  const { api, user } = openSettings([{ ...project, location_name: "Former NAS" }, readOnly]);
  api.route(`GET ${projectPath}`, { body: policies("base", "location") });
  api.route(`PUT ${projectPath}`, { body: policies("saved", "project", { ...manual, capture: "every" }) });
  const { form, choose } = await openEditor(user);
  await choose("Policy scope", "Project");
  const picker = within(await form.findByRole("combobox", { name: "Project" }));
  const target = await picker.findByRole("option", { name: /Desk bracket/ });
  expect(picker.queryByRole("option", { name: /Read-only model/ })).toBeNull();
  expect(form.queryByRole("button", save)).toBeNull();
  await choose("Project", target.textContent ?? "");
  expect(await form.findByText(/inherited from this project's current storage location/i)).toBeTruthy();
  expect(form.queryByText(/Former NAS/)).toBeNull();
  await choose("Capture", "every");
  await user.click(await form.findByRole("button", save));
  expect(await form.findByText(/policy saved/i)).toBeTruthy();
  expect(nth(api.sent("PUT", projectPath), 0).body).toEqual({
    revision: "base",
    kind: "source",
    policy: { ...manual, capture: "every" },
  });
  expect(api.sent("PUT", workshopPath)).toHaveLength(0);
  expect(api.sent("POST", scan)).toHaveLength(0);
});

test("a project list failure offers a retry without giving readers a policy editor", async () => {
  const { api, user } = openSettings([readOnly]);
  const library = "GET /api/projects/library";
  api.route(library, { status: 503 });
  const { form, choose } = await openEditor(user);
  await choose("Policy scope", "Project");
  const retry = await form.findByRole("button", { name: "Retry projects" });
  api.route(library, { body: { storage_configured: true, projects: [readOnly] } });
  await user.click(retry);
  expect(await form.findByText("No projects you can edit.")).toBeTruthy();
  expect(form.queryByRole("button", save)).toBeNull();
  expect(form.queryByRole("button", reset)).toBeNull();
});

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

async function openProjectEditor(user: ReturnType<typeof userEvent.setup>) {
  const editor = await openEditor(user);
  await editor.choose("Policy scope", "Project");
  await editor.form.findByRole("option", { name: /Desk bracket/ });
  await editor.choose("Project", project.id);
  await editor.form.findByRole("combobox", { name: "Capture" });
  return { ...editor, submit: editor.form.getByRole<HTMLButtonElement>("button", save) };
}

test("Settings loads on demand and saves and resets just the selected kind at workshop scope", async () => {
  const { api, user } = openSettings();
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
  const [request] = firstItems(api.sent("PUT", workshopPath), 1);
  expect(request.headers.get("Content-Type")).toBe("application/json");
  expect(request.body).toEqual({ revision: "initial", kind: "mesh", policy: scheduled });
  expect(select("File kind").value).toBe("mesh");
  api.route(`PUT ${workshopPath}`, { body: policies("cleared") });
  await user.click(form.getByRole("button", reset));
  expect(await form.findByText(/inherited from.*default/i)).toBeTruthy();
  expect(select("Capture").value).toBe("manual");
  expect(nth(api.sent("PUT", workshopPath), 1).body).toEqual({ revision: "updated", kind: "mesh", policy: null });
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

test("Settings can override an inherited workshop policy for a named location", async () => {
  const { api, user } = openSettings();
  api.route(`GET ${locationPath}`, { body: policies("nas", "workshop", scheduled) });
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
  expect(nth(api.sent("PUT", locationPath), 0).body).toEqual({ revision: "nas", kind: "source", policy });
  await choose("Policy scope", "Workshop");
  expect(await form.findByText(/inherited from.*default/i)).toBeTruthy();
});

test("a writer still reviews changes in Files without a policy editor", async () => {
  const { api } = openProject({ body: ready });
  const binding = { generation: 5, location_revision: "1" };
  api.route(`POST ${scan}`, { body: { ...binding, changes: [] } });
  await screen.findByText("No external changes.");
  expect(screen.getByRole("button", { name: "Scan again" })).toBeTruthy();
  expect(screen.queryByRole("button", button)).toBeNull();
});

test("the Library list does not offer a policy editor", async () => {
  window.history.replaceState(null, "", "/projects/library");
  fakeApi({ "GET /api/projects/library": { body: { storage_configured: true, projects: [project] } } });
  render(<ProjectsApp />);
  expect(await screen.findByRole("link", { name: "Desk bracket" })).toBeTruthy();
  expect(screen.queryByRole("button", button)).toBeNull();
});

test("invalid numbers block submission and a rejected policy remains editable", async () => {
  const { api, user } = openSettings();
  api.route(`GET ${projectPath}`, { body: policies("base", "project", scheduled) });
  const { form, submit, enter, number } = await openProjectEditor(user);
  for (const value of ["0", "1441", "1.5"]) {
    await enter("Minutes", value);
    expect(number("Minutes").value).toBe(value);
    expect(number("Minutes").getAttribute("aria-invalid")).toBe("true");
    expect(form.getByRole("alert").getAttribute("data-error")).toBe("minutes_out_of_range");
    expect(submit.disabled).toBe(true);
  }
  await enter("Minutes", "1440");
  await enter("Amount", "10001");
  expect(number("Minutes").getAttribute("aria-invalid")).toBe("false");
  expect(number("Amount").getAttribute("aria-invalid")).toBe("true");
  expect(form.getByRole("alert").getAttribute("data-error")).toBe("amount_out_of_range");
  expect(submit.disabled).toBe(true);
  await enter("Amount", "10000");
  api.route(`PUT ${projectPath}`, { status: 422, body: { error: "raw error" } });
  await user.click(submit);
  expect((await form.findByRole("alert")).getAttribute("data-error")).toBe("invalid");
  expect(number("Amount").value).toBe("10000");
  expect(submit.disabled).toBe(false);
  expect(screen.queryByText("raw error")).toBeNull();
});

test("hiding invalid values restores valid defaults without blocking a manual policy", async () => {
  const { api, user } = openSettings();
  api.route(`GET ${projectPath}`, { body: policies("base", "location", scheduled) });
  const { choose, form, submit, enter } = await openProjectEditor(user);
  await enter("Minutes", "1441");
  await enter("Amount", "0");
  await choose("Capture", "manual");
  await choose("Retention", "all");
  expect(form.queryByRole("spinbutton")).toBeNull();
  api.route(`PUT ${projectPath}`, { body: policies("saved", "project") });
  await user.click(submit);
  expect(await form.findByText(/policy saved/i)).toBeTruthy();
  expect(nth(api.sent("PUT", projectPath), 0).body).toEqual({ revision: "base", kind: "source", policy: manual });
});

test("a stale save cannot overwrite another writer's edits; reload obtains the new revision before reset", async () => {
  const { api, user } = openSettings();
  api.route(`GET ${projectPath}`, { body: policies("old") });
  api.route(`PUT ${projectPath}`, { status: 409 });
  const { form, submit, choose, select } = await openProjectEditor(user);
  await choose("Capture", "every");
  await user.click(submit);
  expect((await form.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(select("Capture").value).toBe("every");
  expect(submit.disabled).toBe(true);
  api.route(`GET ${projectPath}`, { body: policies("current", "project", scheduled) });
  await user.click(form.getByRole("button", reload));
  await form.findByRole("spinbutton", { name: "Minutes" });
  expect(select("Capture").value).toBe("scheduled");
  api.route(`PUT ${projectPath}`, { body: policies("new", "workshop") });
  await user.click(form.getByRole("button", reset));
  expect(await form.findByText(/inherited from.*workshop/i)).toBeTruthy();
  expect(nth(api.sent("PUT", projectPath), 1).body).toEqual({ revision: "current", kind: "source", policy: null });
});

test("an incomplete read can be retried and a malformed write reply never reports success", async () => {
  const { api, user } = openSettings();
  api.route(`GET ${projectPath}`, { body: { revision: "incomplete", policies: {} } });
  const { form, choose } = await openEditor(user);
  await choose("Policy scope", "Project");
  await form.findByRole("option", { name: /Desk bracket/ });
  await choose("Project", project.id);
  expect((await form.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  api.route(`GET ${projectPath}`, { body: policies("current", "project", scheduled) });
  await user.click(form.getByRole("button", reload));
  api.route(`PUT ${projectPath}`, { body: { revision: "invalid" } });
  await user.click(await form.findByRole("button", reset));
  expect((await form.findByRole("alert")).getAttribute("data-error")).toBe("unconfirmed");
  expect(form.queryByText(/policy saved/i)).toBeNull();
});

test("a pending save keeps its target and cannot be submitted twice", async () => {
  const { api, user } = openSettings();
  const pending = Promise.withResolvers<{ body: unknown }>();
  api.route(`GET ${projectPath}`, { body: policies("current", "project", manual) });
  api.route(`PUT ${projectPath}`, () => pending.promise);
  const { form, submit, choose, select } = await openProjectEditor(user);
  await choose("Capture", "scheduled");
  const editor = screen.getByRole("form", button);
  act(() => {
    fireEvent.submit(editor);
    fireEvent.submit(editor);
  });
  expect((await form.findByRole("status")).getAttribute("data-state")).toBe("saving");
  expect(select("Policy scope").disabled).toBe(true);
  expect(select("Project").disabled).toBe(true);
  expect(select("File kind").disabled).toBe(true);
  expect(submit.disabled).toBe(true);
  expect(form.getByRole<HTMLButtonElement>("button", reset).disabled).toBe(true);
  expect(api.sent("PUT", projectPath)).toHaveLength(1);
  pending.resolve({ body: policies("saved", "project", { ...manual, capture: "scheduled" }) });
  expect(await form.findByText(/policy saved/i)).toBeTruthy();
});

test("reopening during a save keeps the new draft bound to the version it actually read", async () => {
  const { api, user } = openSettings();
  const pending = Promise.withResolvers<{ body: unknown }>();
  api.route(`GET ${projectPath}`, { body: policies("base") });
  api.route(`PUT ${projectPath}`, () => pending.promise);
  const initial = await openProjectEditor(user);
  await initial.choose("Capture", "every");
  await user.click(initial.submit);
  await initial.form.findByText(/saving/i);
  await user.click(screen.getByRole("button", button));
  const next = await openProjectEditor(user);
  await next.choose("Retention", "progressive");
  await act(async () => pending.resolve({ body: policies("conflicting", "project", { ...manual, capture: "every" }) }));
  api.route(`PUT ${projectPath}`, { status: 409 });
  await user.click(next.submit);
  await next.form.findByRole("alert");
  expect(nth(api.sent("PUT", projectPath), 1).body).toMatchObject({ revision: "base" });
});
