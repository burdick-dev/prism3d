import { expect, jest, test } from "bun:test";
import { focusManager } from "@tanstack/react-query";
import { act, screen, within } from "@testing-library/react";
import {
  apply,
  detail,
  endpoint,
  history,
  mesh,
  openProject,
  pending,
  project,
  ready,
  scan,
} from "./directory-fixtures";

const binding = { generation: 7, location_revision: "1" };
const empty = { ...binding, changes: [] };
const modified = {
  kind: "modified",
  path: "Clamp/clip.obj",
  previous_path: null,
  file_id: "part",
  revision_id: "clip",
  revision_number: 1,
  size: 4300,
  sha256: "b".repeat(64),
  model_id: "clamp",
};
const added = {
  ...modified,
  kind: "new",
  path: "Clamp/slice.gcode",
  file_id: null,
  revision_id: null,
  revision_number: null,
};
const busy = { ...added, path: "Clamp/draft.obj", kind: "pending", sha256: null };
const external = { ...mesh, id: "edit", origin: "external", saved_by: null };
const changesPanel = { name: "External changes" };
const again = { name: "Scan again" };

function review(...changes: unknown[]) {
  const opened = openProject({ body: ready });
  opened.api.route(`POST ${scan}`, { body: { ...binding, changes } });
  return opened;
}

async function row(change: { path: string } = modified) {
  return within(await screen.findByRole("group", { name: change.path }));
}

test("readers see external provenance, never an invented author, local upload or unpublished path", async () => {
  const part = { ...history.files[1], revisions: [external] };
  const { api, user } = openProject({ body: ready }, false, { ...history, files: [history.files[0], part] });
  api.route(`POST ${scan}`, { body: { ...binding, changes: [busy] } });
  await screen.findByRole("link", { name: "Download project.json" });
  const saved = within(await screen.findByRole("group", { name: "clip.obj, revision 1" }));
  await user.click(saved.getByLabelText(/Details for/));
  expect(saved.getByText(/External edit/)).toBeTruthy();
  expect(saved.queryByText(/Saved by|Local upload/)).toBeNull();
  expect(saved.getByRole("link", { name: /Download/ })).toBeTruthy();
  expect(screen.queryByRole("region", changesPanel)).toBeNull();
  expect(screen.queryByText(busy.path)).toBeNull();
  expect(api.sent("POST", scan)).toHaveLength(0);
});

test("one read-only scan on open, then a manual rescan checks the working copies again", async () => {
  const { user, api } = review();
  expect(await screen.findByText("No external changes.")).toBeTruthy();
  const view = within(screen.getByRole("region", changesPanel));
  expect(view.getByRole("heading", changesPanel)).toBeTruthy();
  const scans = api.sent("POST", scan);
  expect(scans).toHaveLength(1);
  expect(scans[0].headers.get("Content-Type")).toBe("application/json");
  expect(scans[0].body).toEqual({});
  api.route(`POST ${scan}`, { body: { ...binding, changes: [modified] } });
  await user.click(view.getByRole("button", again));
  const change = await row();
  expect(change.getByText(modified.path)).toBeTruthy();
  expect(change.getByText(/4.3 kB/)).toBeTruthy();
  expect(change.getByText(/revision 1/i)).toBeTruthy();
  expect(change.queryByRole("combobox")).toBeNull();
  expect(api.sent("POST", apply)).toHaveLength(0);
});

test("automatic policies rescan after a minute and stop when the service returns to manual review", async () => {
  jest.useFakeTimers();
  try {
    const { api } = openProject({ body: ready });
    api.route(`POST ${scan}`, { body: { ...empty, capture: { revision: "policy", paths: [] } } });
    await act(async () => {});
    expect(screen.getByText(/Automatic capture is on/)).toBeTruthy();
    api.route(`POST ${scan}`, { body: { ...binding, changes: [modified], capture: null } });
    await act(async () => jest.advanceTimersByTime(59_999));
    expect(api.sent("POST", scan)).toHaveLength(1);
    await act(async () => jest.advanceTimersByTime(1));
    expect(screen.getByText(modified.path)).toBeTruthy();
    await act(async () => jest.advanceTimersByTime(60_000));
    expect(api.sent("POST", scan)).toHaveLength(2);
    expect(api.sent("POST", apply)).toHaveLength(0);
  } finally {
    jest.useRealTimers();
  }
});

async function visibility(visible: boolean | undefined) {
  await act(async () => focusManager.setFocused(visible));
}

test("a scan that finishes in the background cannot save until a new visible scan confirms an edit", async () => {
  const { api } = openProject({ body: ready });
  const initial = Promise.withResolvers<{ body: unknown }>();
  api.route(`POST ${scan}`, () => initial.promise);
  const capture = { revision: "policy", paths: [modified.path] };
  await screen.findByText(/Scanning working copies/);
  try {
    await visibility(false);
    await act(async () => initial.resolve({ body: { ...binding, changes: [modified], capture } }));
    expect(api.sent("POST", apply)).toHaveLength(0);
    const current = { ...modified, sha256: "c".repeat(64) };
    api.route(`POST ${scan}`, { body: { ...binding, changes: [current], capture } });
    api.route(`POST ${apply}`, { status: 409 });
    await visibility(true);
    expect(api.sent("POST", apply).map(({ body }) => body)).toEqual([
      { ...binding, automatic: "policy", change: current },
    ]);
  } finally {
    await visibility(undefined);
  }
});

test("a scan spanning a hidden tab is stale even if its reply arrives after visibility returns", async () => {
  const { api } = openProject({ body: ready });
  const initial = Promise.withResolvers<{ body: unknown }>();
  api.route(`POST ${scan}`, () => initial.promise);
  await screen.findByText(/Scanning working copies/);
  try {
    await visibility(false);
    api.route(`POST ${scan}`, { body: empty });
    await visibility(true);
    const capture = { revision: "policy", paths: [modified.path] };
    await act(async () => initial.resolve({ body: { ...binding, changes: [modified], capture } }));
    expect(api.sent("POST", apply)).toHaveLength(0);
    expect(screen.getByText("No external changes.")).toBeTruthy();
  } finally {
    await visibility(undefined);
  }
});

test("an automatic permission refusal rescans before saving another eligible edit", async () => {
  const { api } = openProject({ body: ready });
  const other = { ...modified, file_id: "second", path: "other.obj", revision_id: "other" };
  const changes = [modified, other];
  const capture = { revision: "policy", paths: changes.map((item) => item.path) };
  const after = { ...binding, changes, capture: { ...capture, paths: [other.path] } };
  api.route(`POST ${scan}`, { body: { ...binding, changes, capture } });
  api.route(`POST ${apply}`, () => {
    api.route(`POST ${scan}`, { body: after });
    api.route(`POST ${apply}`, () => {
      api.route(`POST ${scan}`, { body: empty });
      return { body: { file_id: other.file_id, revision_id: "next" } };
    });
    return { status: 403 };
  });
  await screen.findByText("No external changes.");
  expect(api.sent("POST", scan).length).toBeGreaterThanOrEqual(3);
  expect(api.sent("POST", apply).map(({ body }) => body)).toEqual(
    changes.map((change) => ({ ...binding, change, automatic: "policy" })),
  );
});

test("a policy captures only a due edit and does not retry a rejected automatic save", async () => {
  const { api, user } = openProject({ body: ready });
  const capture = { revision: "policy", paths: [modified.path] };
  api.route(`POST ${scan}`, { body: { ...binding, changes: [added, modified], capture } });
  api.route(`POST ${apply}`, { status: 409 });
  await screen.findByText(/Scan again and review/);
  expect(screen.queryByText(/Automatic capture.*paused.*Scan again/i)).toBeTruthy();
  expect(screen.queryByText(/every minute/)).toBeNull();
  expect(api.sent("POST", apply).map(({ body }) => body)).toEqual([
    { ...binding, automatic: "policy", change: modified },
  ]);
  await user.click(screen.getByRole("button", again));
  expect((await row()).getByRole("button", { name: "Save revision" })).toBeTruthy();
  expect(screen.getByText(/every minute/)).toBeTruthy();
  expect(api.sent("POST", apply)).toHaveLength(1);
});

test("a failed automatic scan shows checks paused until Scan again, even after returning to the tab", async () => {
  const { api, user } = openProject({ body: ready });
  const automatic = { ...empty, capture: { revision: "policy", paths: [] } };
  api.route(`POST ${scan}`, { body: automatic });
  await screen.findByText(/every minute/);
  api.route(`POST ${scan}`, { status: 503 });
  await user.click(screen.getByRole("button", again));
  await screen.findByRole("alert");
  api.route(`POST ${scan}`, { body: automatic });
  await visibility(false);
  await visibility(undefined);
  expect(screen.queryByText(/Automatic capture.*paused.*Scan again/i)).toBeTruthy();
  expect(screen.queryByText(/every minute/)).toBeNull();
  await user.click(screen.getByRole("button", again));
  expect(await screen.findByText(/every minute/)).toBeTruthy();
});

test("Scan again recovers a committed automatic save after a lost reply even if the directory is clean", async () => {
  const { api, user } = openProject({ body: ready });
  const capture = { revision: "policy", paths: [modified.path] };
  api.route(`POST ${scan}`, { body: { ...binding, changes: [modified], capture } });
  api.route(`POST ${apply}`, () => {
    throw new TypeError("Connection lost");
  });
  await screen.findByRole("alert");
  const child = { ...external, parent_revision_id: mesh.id, automatic: true };
  const part = { ...history.files[1], revisions: [mesh, child] };
  api.route(`GET ${detail}/files`, { body: { ...history, files: [history.files[0], part] } });
  api.route(`GET ${endpoint}`, { body: { ...ready, directory: "Projects/Updated bracket" } });
  api.route(`POST ${scan}`, { body: { ...empty, generation: 8, capture: { ...capture, paths: [] } } });
  await user.click(screen.getByRole("button", again));
  await screen.findByText("No external changes.");
  expect(screen.queryByText("Captured automatically")).toBeTruthy();
  expect(screen.queryByText("Projects/Updated bracket")).toBeTruthy();
  expect(api.sent("POST", apply)).toHaveLength(1);
});

test("after a lost apply receipt, Scan again checks publication before scanning", async () => {
  const { api, user } = review(modified);
  const item = await row();
  api.route(`POST ${apply}`, { body: { file_id: "part" } });
  await user.click(item.getByRole("button", { name: "Save revision" }));
  await screen.findByRole("alert");
  api.route(`GET ${endpoint}`, { body: pending });
  await user.click(screen.getByRole("button", again));
  expect(screen.queryByRole("button", { name: "Prepare working directory" })).toBeTruthy();
  expect(screen.queryByRole("region", changesPanel)).toBeNull();
  expect(api.sent("POST", scan)).toHaveLength(1);
});

test("a rejected manual edit stays manual if it becomes due during recovery", async () => {
  const { api, user } = openProject({ body: ready });
  const review = { ...binding, changes: [modified], capture: { revision: "policy", paths: [] } };
  api.route(`POST ${scan}`, { body: review });
  const item = await row();
  api.route(`POST ${apply}`, { status: 409 });
  await user.click(item.getByRole("button", { name: "Save revision" }));
  await screen.findByRole("alert");
  api.route(`POST ${scan}`, { body: { ...review, capture: { revision: "policy", paths: [modified.path] } } });
  await user.click(screen.getByRole("button", again));
  expect(api.sent("POST", apply)).toHaveLength(1);
  expect((await row()).getByRole("button", { name: "Save revision" })).toBeTruthy();
});

test("each automatic save waits for a new generation before capturing the next file", async () => {
  const { api } = openProject({ body: ready });
  const other = { ...modified, path: "other.obj", file_id: "second", revision_id: "old" };
  const capture = { revision: "policy", paths: [modified.path, other.path] };
  api.route(`POST ${scan}`, { body: { ...binding, changes: [modified, other], capture } });
  const saving = Promise.withResolvers<{ body: unknown }>();
  api.route(`POST ${apply}`, () => saving.promise);
  await screen.findByText("Applying change…");
  expect(api.sent("POST", apply)).toHaveLength(1);
  const next = { ...binding, generation: 8, changes: [other], capture: { ...capture, paths: [other.path] } };
  api.route(`POST ${scan}`, { body: next });
  api.route(`POST ${apply}`, () => {
    api.route(`POST ${scan}`, { body: { ...empty, generation: 9 } });
    return { body: { file_id: other.file_id, revision_id: "new" } };
  });
  saving.resolve({ body: { file_id: modified.file_id, revision_id: "edit" } });
  await screen.findByText("No external changes.");
  expect(api.sent("POST", apply).map(({ body }) => body)).toEqual([
    { ...binding, change: modified, automatic: "policy" },
    { ...binding, generation: 8, change: other, automatic: "policy" },
  ]);
});

test("a malformed policy cannot automatically confirm a new file", async () => {
  const { api } = openProject({ body: ready });
  const capture = { revision: "policy", paths: [added.path] };
  api.route(`POST ${scan}`, { body: { ...binding, changes: [added], capture } });
  await screen.findByText(/Could not check for external changes/);
  expect(api.sent("POST", apply)).toHaveLength(0);
});

test("a pending file cannot be saved, and gets only one automatic follow-up even when still busy", async () => {
  jest.useFakeTimers();
  try {
    const { api } = review(busy);
    await act(async () => {});
    const waiting = within(screen.getByRole("group", { name: busy.path }));
    expect(waiting.getByText(/busy.*too new.*too large/i)).toBeTruthy();
    expect(waiting.queryByRole("button")).toBeNull();
    api.route(`POST ${scan}`, { body: { ...binding, changes: [busy, modified] } });
    await act(async () => jest.advanceTimersByTime(3000));
    expect(screen.getByText(modified.path)).toBeTruthy();
    api.route(`POST ${scan}`, { body: empty });
    await act(async () => jest.advanceTimersByTime(30000));
    expect(screen.getByText(busy.path)).toBeTruthy();
    expect(api.sent("POST", apply)).toHaveLength(0);
  } finally {
    jest.useRealTimers();
  }
});

test("a manual scan can also find a new file before the editor has finished writing it", async () => {
  const { api } = review();
  await screen.findByText("No external changes.");
  api.route(`POST ${scan}`, { body: { ...binding, changes: [busy] } });
  jest.useFakeTimers();
  try {
    await act(async () => screen.getByRole<HTMLButtonElement>("button", again).click());
    expect(screen.getByText(busy.path)).toBeTruthy();
    api.route(`POST ${scan}`, { body: { ...binding, changes: [modified] } });
    await act(async () => jest.advanceTimersByTime(3000));
    expect(screen.getByText(modified.path)).toBeTruthy();
  } finally {
    jest.useRealTimers();
  }
});

test("an older service with no scan endpoint keeps the directory and never reports an empty scan", async () => {
  const { api, user } = openProject({ body: ready });
  await screen.findByRole("link", { name: "Download project.json" });
  await act(async () => {});
  expect(screen.queryByRole("region", changesPanel)).toBeNull();
  expect(screen.queryByRole("alert")).toBeNull();
  api.route("GET /api/projects/library", { body: { storage_configured: true, projects: [project] } });
  await user.click(screen.getByRole("link", { name: "Back to Library" }));
  await user.click(await screen.findByRole("link", { name: project.title }));
  await screen.findByRole("link", { name: "Download project.json" });
  await visibility(false);
  await visibility(undefined);
  expect(api.sent("POST", scan)).toHaveLength(1);
});

test("an incomplete publish after a successful save pauses scans until the directory is ready again", async () => {
  const { api, user } = review(modified);
  const item = await row();
  api.route(`POST ${apply}`, { body: { file_id: "part", revision_id: "edit" } });
  api.route(`GET ${endpoint}`, { body: pending });
  await user.click(item.getByRole("button", { name: "Save revision" }));
  expect(await screen.findByRole("button", { name: "Prepare working directory" })).toBeTruthy();
  expect(screen.queryByRole("region", changesPanel)).toBeNull();
  expect(api.sent("POST", scan)).toHaveLength(1);
});

test("reopening a project waits for current directory status before trusting a cached ready flag", async () => {
  const { api, user } = review(modified);
  await row();
  api.route("GET /api/projects/library", { body: { storage_configured: true, projects: [project] } });
  await user.click(screen.getByRole("link", { name: "Back to Library" }));
  const status = Promise.withResolvers<{ status: number }>();
  api.route(`GET ${endpoint}`, () => status.promise);
  await user.click(await screen.findByRole("link", { name: project.title }));
  await screen.findByRole("heading", { name: project.title });
  await act(async () => status.resolve({ status: 404 }));
  expect(screen.queryByRole("region", changesPanel)).toBeNull();
  expect(api.sent("POST", scan)).toHaveLength(1);
});

test("a regular model write replaces an in-flight scan with a fresh review", async () => {
  const { api, user } = review();
  const stale = Promise.withResolvers<{ body: unknown }>();
  api.route(`POST ${scan}`, () => stale.promise);
  await screen.findByText(/Scanning working copies/);
  api.route(`POST ${scan}`, { body: { ...binding, changes: [modified] } });
  api.route(`PUT ${detail}/files/part/model`, { body: { file_id: "part", model_id: null } });
  await user.selectOptions(await screen.findByRole("combobox", { name: "Model for clip.obj" }), "Project files");
  await row();
  await act(async () => stale.resolve({ body: empty }));
  expect(screen.getByText(modified.path)).toBeTruthy();
});

test("an offline rescan withdraws obsolete write actions without losing saved history", async () => {
  const { api, user } = review(modified);
  await row();
  api.route(`POST ${scan}`, { status: 503, body: { error: "/private/storage" } });
  await user.click(screen.getByRole("button", again));
  expect((await screen.findByRole("alert")).textContent).toMatch(/offline/i);
  expect(screen.queryByText(/No external changes|private\/storage/)).toBeNull();
  expect(screen.queryByText(modified.path)).toBeNull();
  expect(screen.getByRole("link", { name: "Download clip.obj, revision 1" })).toBeTruthy();
  api.route(`POST ${scan}`, { body: empty });
  await user.click(screen.getByRole("button", again));
  expect(await screen.findByText("No external changes.")).toBeTruthy();
});

test.each([
  ["invalid generation", { ...empty, generation: -1 }],
  ["another location", { ...empty, location_revision: "2" }],
  ["missing list", binding],
  ["unknown action", { ...empty, changes: [{ ...modified, kind: "delete" }] }],
  ["host path", { ...empty, changes: [{ ...modified, path: "/private/file" }] }],
  ["unsafe old path", { ...empty, changes: [{ ...modified, kind: "renamed", previous_path: "../private" }] }],
  ["missing baseline", { ...empty, changes: [{ ...modified, revision_id: null }] }],
  ["invalid digest", { ...empty, changes: [{ ...modified, sha256: "not-a-hash" }] }],
  ["duplicate paths", { ...empty, changes: [modified, { ...modified, kind: "missing" }] }],
] as const)("a scan with %s offers no action, path or all-clear", async (_, body) => {
  const { api } = review();
  api.route(`POST ${scan}`, { body });
  const view = within(await screen.findByRole("region", changesPanel));
  expect(await view.findByRole("alert")).toBeTruthy();
  expect(view.getByRole("button", again)).toBeTruthy();
  expect(view.queryByRole("group")).toBeNull();
  expect(view.queryByText(/private|No external changes/)).toBeNull();
});

test("a slow first history read cannot hide a file added from review or leave the old file count", async () => {
  const { api, user } = review({ ...added, model_id: null });
  const initial = Promise.withResolvers<{ body: unknown }>();
  api.route(`GET ${detail}/files`, () => initial.promise);
  const item = await row(added);
  const file = { id: "slice", model_id: null, file_name: "slice.gcode", kind: "sliced" };
  const updated = { ...file, revisions: [{ ...external, file_name: file.file_name }] };
  api.route(`GET ${detail}/files`, { body: { ...history, files: [...history.files, updated] } });
  api.route(`POST ${apply}`, { body: { file_id: file.id, revision_id: external.id } });
  api.route(`POST ${scan}`, { body: empty });
  await user.click(item.getByRole("button", { name: "Add file" }));
  await screen.findByText("No external changes.");
  await act(async () => initial.resolve({ body: history }));
  expect(await screen.findByRole("link", { name: "Download slice.gcode, revision 1" })).toBeTruthy();
  expect(screen.getByText("3 files")).toBeTruthy();
});

test("saving an edit sends the reviewed snapshot once and refreshes history, project, status and scan", async () => {
  const { api, user } = review(modified, added);
  const change = await row();
  const saving = Promise.withResolvers<{ body: unknown }>();
  api.route(`POST ${apply}`, () => saving.promise);
  await user.click(change.getByRole("button", { name: "Save revision" }));
  const panel = within(screen.getByRole("region", changesPanel));
  expect(panel.getByRole<HTMLButtonElement>("button", again).disabled).toBe(true);
  expect(panel.getByRole<HTMLButtonElement>("button", { name: "Add file" }).disabled).toBe(true);
  const requests = api.sent("POST", apply);
  expect(requests).toHaveLength(1);
  expect(requests[0].headers.get("Content-Type")).toBe("application/json");
  expect(requests[0].body).toEqual({ ...binding, change: modified });
  const child = { ...external, parent_revision_id: mesh.id };
  const part = { ...history.files[1], revisions: [mesh, child] };
  api.route(`GET ${detail}/files`, { body: { ...history, files: [history.files[0], part] } });
  api.route(`GET ${detail}`, { body: { ...project, title: "Updated bracket" } });
  api.route(`GET ${endpoint}`, { body: { ...ready, directory: "Projects/Updated bracket" } });
  api.route(`POST ${scan}`, { body: empty });
  saving.resolve({ body: { file_id: "part", revision_id: child.id } });
  expect(await screen.findByText("No external changes.")).toBeTruthy();
  expect(await screen.findByText("Projects/Updated bracket")).toBeTruthy();
  expect(await screen.findByRole("heading", { name: "Updated bracket" })).toBeTruthy();
  const saved = within(await screen.findByRole("group", { name: "clip.obj, revision 2" }));
  expect(saved.getByText(/External edit/)).toBeTruthy();
  expect(saved.getByText(/From revision 1/)).toBeTruthy();
  expect(screen.getByText("2 files")).toBeTruthy();
});

test.each([
  [null, "clamp"],
  ["clamp", null],
] as const)(
  "a new file suggests model %s, accepts a different choice and never infers inputs",
  async (suggestion, choice) => {
    const change = { ...added, model_id: suggestion };
    const { api, user } = review(change);
    const item = await row(change);
    const select = item.getByRole<HTMLSelectElement>("combobox", { name: "Model" });
    expect(select.value).toBe(suggestion ?? "");
    expect(item.queryByRole("checkbox")).toBeNull();
    expect(item.getByText(/not .*run/i)).toBeTruthy();
    await user.selectOptions(select, choice ?? "Unassigned");
    expect(api.sent("POST", apply)).toHaveLength(0);
    api.route(`POST ${apply}`, { body: { file_id: "slice", revision_id: "new" } });
    api.route(`POST ${scan}`, { body: empty });
    await user.click(item.getByRole("button", { name: "Add file" }));
    expect(await screen.findByText("No external changes.")).toBeTruthy();
    expect(api.sent("POST", apply)[0].body).toEqual({ ...binding, change, model_id: choice });
  },
);

test("a conflict explicitly branches from the older revision and requires a fresh decision after a rescan", async () => {
  const conflict = { ...modified, kind: "conflict" };
  const { api, user } = review(conflict);
  const change = await row();
  const branch = { name: "Save branch" };
  const consent = { name: "Keep the newer revision and save a branch" };
  expect(change.getByText(/older.*revision 1/i)).toBeTruthy();
  expect(change.queryByRole("button", { name: "Save revision" })).toBeNull();
  expect(change.getByRole<HTMLButtonElement>("button", branch).disabled).toBe(true);
  await user.click(change.getByRole("checkbox", consent));
  await user.click(screen.getByRole("button", again));
  const refreshed = await row();
  expect(refreshed.getByRole<HTMLButtonElement>("button", branch).disabled).toBe(true);
  expect(api.sent("POST", apply)).toHaveLength(0);
  await user.click(refreshed.getByRole("checkbox", consent));
  api.route(`POST ${apply}`, { body: { file_id: "part", revision_id: "branch" } });
  api.route(`POST ${scan}`, { body: empty });
  await user.click(refreshed.getByRole("button", branch));
  expect(await screen.findByText("No external changes.")).toBeTruthy();
  expect(api.sent("POST", apply)[0].body).toEqual({ ...binding, change: conflict });
});

test("the pending follow-up never replaces a stale write error with a new review", async () => {
  jest.useFakeTimers();
  try {
    const { api } = review(modified, busy);
    api.route(`POST ${apply}`, { status: 409 });
    await act(async () => {});
    api.route(`POST ${scan}`, { body: empty });
    await act(async () => screen.getByRole<HTMLButtonElement>("button", { name: "Save revision" }).click());
    await act(async () => jest.advanceTimersByTime(3000));
    expect(screen.getByRole("alert").textContent).toMatch(/scan again/i);
    expect(api.sent("POST", scan)).toHaveLength(1);
  } finally {
    jest.useRealTimers();
  }
});

test.each([
  ["Confirm move", { ...modified, kind: "renamed", previous_path: "Old/clip.obj" }, /Old\/clip\.obj/],
  ["Restore copy", { ...modified, kind: "missing" }, /nothing.*deleted|not.*delete/i],
] as const)("%s retains the existing file and revision", async (action, change, explanation) => {
  const { api, user } = review(change);
  const item = await row();
  expect(item.getByText(explanation)).toBeTruthy();
  expect(item.getAllByRole("button")).toHaveLength(1);
  expect(item.queryByRole("combobox")).toBeNull();
  api.route(`POST ${apply}`, { body: { file_id: "part", revision_id: "clip" } });
  api.route(`POST ${scan}`, { body: empty });
  await user.click(item.getByRole("button", { name: action }));
  expect(await screen.findByText("No external changes.")).toBeTruthy();
  expect(api.sent("POST", apply)[0].body).toEqual({ ...binding, change });
});

test.each([
  [409, /stale|changed/i, { error: "/private/storage" }],
  [422, /reject/i, { error: "/private/storage" }],
  [503, /offline/i, { error: "/private/storage" }],
  [200, /could not confirm/i, { file_id: "part" }],
  [200, /could not confirm/i, { file_id: "different", revision_id: "edit" }],
] as const)(
  "an unconfirmed apply (%i) requires an explicit rescan before another write",
  async (status, message, body) => {
    const { api, user } = review(modified, busy);
    const item = await row();
    api.route(`POST ${apply}`, { status, body });
    api.route(`POST ${scan}`, { body: empty });
    await user.click(item.getByRole("button", { name: "Save revision" }));
    expect((await screen.findByRole("alert")).textContent).toMatch(message);
    expect(screen.queryByText(/private|No external changes/)).toBeNull();
    expect(screen.queryByRole("button", { name: "Save revision" })).toBeNull();
    expect(api.sent("POST", scan)).toHaveLength(1);
    await user.click(screen.getByRole("button", again));
    expect(await screen.findByText("No external changes.")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(api.sent("POST", scan)).toHaveLength(2);
  },
);
