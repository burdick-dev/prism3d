import { expect, test } from "bun:test";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { ProjectsApp } from "../app";
import { detail, history, mesh, project } from "./directory-fixtures";

const model = { id: "12345678-aaaa-4000-8000-123456789abc", name: "Clamp" };
const empty = { id: "12345678-bbbb-4000-8000-123456789abc", name: "Spare" };
const earlier = { ...mesh, id: "12345678-cccc-4000-8000-123456789abc" };
const latest = { ...mesh, file_name: "wide.obj", parent_revision_id: earlier.id, origin: "parent" };
const part = { ...nth(history.files, 1), model_id: model.id, revisions: [earlier, latest] };
const files = { generation: 7, models: [model, empty], files: [history.files[0], part] };
const first = {
  id: "12345678-dddd-4000-8000-123456789abc",
  name: "First fit",
  created_by: "Alex",
  created_at: earlier.saved_at,
  generation: 3,
  release: false,
  file_count: 1,
  description: "Before widening the clip",
};
const second = { ...first, id: "12345678-eeee-4000-8000-123456789abc", name: "Wide fit", description: null };
const snapshots = `${detail}/snapshots`;

function libraryApi() {
  const api = fakeApi({
    "GET /api/projects/library": { body: { projects: [project] } },
    [`GET ${detail}`]: { body: { ...project, can_move: false } },
    [`GET ${detail}/files`]: { body: files },
    [`GET ${snapshots}`]: { body: { snapshots: [second, first] } },
  });
  for (const item of [first, second]) {
    const revision = item === first ? earlier : latest;
    const entry = {
      ...revision,
      id: part.id,
      model_id: model.id,
      kind: part.kind,
      revision_id: revision.id,
      revision_number: item === first ? 1 : 2,
    };
    api.route(`GET ${snapshots}/${item.id}`, {
      body: { ...project, ...item, project_id: project.id, models: [model], files: [entry], dependencies: [] },
    });
  }
  return api;
}

function open(fragment: string, previous?: string) {
  const api = libraryApi();
  const path = "/projects/library/bracket";
  window.history.replaceState(null, "", `${path}#${previous ?? fragment}`);
  if (previous) window.history.pushState(null, "", `${path}#${fragment}`);
  const user = userEvent.setup();
  render(<ProjectsApp />);
  return { user, api };
}

test("opening an empty model focuses its named group rather than a file from another model", async () => {
  open(`model-${empty.id}`);
  const group = await screen.findByRole("region", { name: empty.name });
  expect(within(group).getByText("No files yet.")).toBeTruthy();
  expect(document.activeElement === group).toBe(true);
});

test("Back reveals the whole model across file filters and leaves the browser usable", async () => {
  const { user } = open("files", `model-${model.id}`);
  const search = await screen.findByRole<HTMLInputElement>("searchbox", { name: "Find files" });
  await user.type(search, "assembly");
  expect(screen.queryByRole("region", { name: model.name })).toBeNull();
  act(() => window.history.back());
  const group = await screen.findByRole("region", { name: model.name });
  expect(document.activeElement === group).toBe(true);
  expect(search.value).toBe("");
  expect(within(group).getByRole("group", { name: "clip.obj, revision 1" })).toBeTruthy();
  const browser = within(screen.getByRole("navigation", { name: "File browser" }));
  await user.click(browser.getByRole("button", { name: /wide\.obj/ }));
  expect(window.location.hash).toBe("");
  expect(screen.queryByRole("group", { name: "clip.obj, revision 1" })).toBeNull();
});

test("Back to a project focuses the chosen older save, not the project title or latest save", async () => {
  const { api, user } = open(`revision-${earlier.id}`);
  const pending = Promise.withResolvers<{ body: typeof files }>();
  api.route(`GET ${detail}/files`, () => pending.promise);
  await screen.findByText("Loading project files…");
  await user.click(screen.getByRole("link", { name: "Back to Library" }));
  await screen.findByRole("link", { name: project.title });
  act(() => window.history.back());
  const heading = await screen.findByRole("heading", { name: project.title });
  expect(document.activeElement === heading).toBe(false);
  await act(async () => pending.resolve({ body: files }));
  const restored = await screen.findByRole("group", { name: "clip.obj, revision 1" });
  await waitFor(() => expect(document.activeElement === restored).toBe(true));
});

test("Back to an unavailable revision clears the previous latest-only file selection", async () => {
  const { user } = open("files", "revision-12345678-ffff-4000-8000-123456789abc");
  const browser = within(await screen.findByRole("navigation", { name: "File browser" }));
  await user.click(browser.getByRole("button", { name: /wide\.obj/ }));
  expect(screen.queryByRole("group", { name: "clip.obj, revision 1" })).toBeNull();
  act(() => window.history.back());
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("revision_unavailable");
  expect(await screen.findByRole("group", { name: "clip.obj, revision 1" })).toBeTruthy();
  expect(browser.queryByRole("button", { pressed: true })).toBeNull();
});

test("a snapshot link opens the exact saved details and still allows changing and closing them", async () => {
  const { user } = open(`snapshot-${first.id}`);
  const title = await screen.findByRole("heading", { name: first.name });
  expect(document.activeElement === title).toBe(true);
  expect(screen.getByRole("button", { name: "View snapshot First fit", pressed: true })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Download ZIP" }).getAttribute("href")).toBe(
    `${snapshots}/${first.id}/download`,
  );
  await user.click(screen.getByRole("button", { name: "View snapshot Wide fit" }));
  await screen.findByRole("heading", { name: second.name });
  expect(window.location.hash).toBe("");
  await user.click(screen.getByRole("button", { name: "Snapshots", expanded: true }));
  expect(screen.queryByRole("region", { name: "Snapshots" })).toBeNull();
});

test("Back between snapshot links replaces the loaded selection and focuses its details", async () => {
  open(`snapshot-${second.id}`, `snapshot-${first.id}`);
  await screen.findByRole("heading", { name: second.name });
  act(() => window.history.back());
  const title = await screen.findByRole("heading", { name: first.name });
  expect(document.activeElement === title).toBe(true);
  expect(screen.queryByRole("heading", { name: second.name })).toBeNull();
});

test.each(["model", "revision", "snapshot"])(
  "a missing %s is explicit and never selects another save",
  async (kind) => {
    open(`${kind}-12345678-ffff-4000-8000-123456789abc`);
    expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe(`${kind}_unavailable`);
    expect(screen.queryByRole("link", { name: "Download ZIP" })).toBeNull();
    expect(screen.queryByRole("button", { pressed: true })).toBeNull();
  },
);

test("a snapshot link with no snapshot support reports unavailability without hiding file history", async () => {
  const { api } = open(`snapshot-${first.id}`);
  api.route(`GET ${detail}/files`, { body: history });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("snapshot_unavailable");
  expect(screen.getByRole("group", { name: "clip.obj, revision 1" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Snapshots" })).toBeNull();
});
