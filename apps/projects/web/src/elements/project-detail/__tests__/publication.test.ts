import { afterEach, expect, jest, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import type { ExternalChange } from "../../../project-files/external-api";
import { cleanupProjectsFixture } from "../../../screen/__tests__/fixture";
import {
  applyPath,
  archive,
  conflict,
  detail,
  directoryPath,
  fixture,
  project,
  publication,
  scan,
  scanPath,
} from "./fixture";

afterEach(cleanupProjectsFixture);

test("a reader can download the last published manifest but cannot scan or prepare the working directory", async () => {
  const { ui, sent } = fixture({
    record: { ...project, can_move: false },
    routes: {
      [`GET ${directoryPath}`]: { body: { ...publication, ready: false } },
    },
  });
  const view = within(await ui.findByRole("region", { name: "Working directory" }));
  expect(view.getByRole("status").getAttribute("data-state")).toBe("pending");
  expect(view.getByRole("link", { name: "Download project.json" }).getAttribute("href")).toBe(`${detail}/project.json`);
  expect(view.queryByRole("button", { name: "Retry update" })).toBeNull();
  expect(ui.queryByRole("region", { name: "External changes" })).toBeNull();
  expect(sent("POST", scanPath)).toHaveLength(0);
});

test("a blocked publish retains the previous manifest without exposing a server path", async () => {
  const { ui, sent } = fixture({
    routes: {
      [`GET ${directoryPath}`]: { body: { ...publication, ready: false } },
      [`POST ${directoryPath}`]: { status: 409, body: { error: "/private/volume/already-there" } },
    },
  });
  const view = within(await ui.findByRole("region", { name: "Working directory" }));
  fireEvent.click(view.getByRole("button", { name: "Retry update" }));
  const alert = await view.findByRole("alert");
  expect(alert.getAttribute("data-error")).toBe("file_blocks");
  expect(alert.textContent).toBe("An existing file blocks publication. Move it aside and try again.");
  expect(view.getByRole("link", { name: "Download project.json" }).getAttribute("href")).toBe(`${detail}/project.json`);
  expect(sent("POST", directoryPath)[0]?.body).toEqual({});
});

test("move requires an explicit available target and replaces the old binding after confirmation", async () => {
  const { ui, root, route, sent } = fixture({
    routes: {
      [`GET ${directoryPath}`]: { body: publication },
      "GET /api/projects/storage/destinations": { body: { locations: [archive] } },
    },
  });
  route(`POST ${detail}/move`, () => {
    const moved = { ...project, location_id: archive.id, location_name: archive.name, location_revision: "2" };
    route(`GET ${detail}`, { body: moved });
    route(`GET ${directoryPath}`, {
      body: { ...publication, location_id: archive.id, location_revision: "2", ready: false, published: false },
    });
    return { body: moved };
  });
  const open = await ui.findByRole("button", { name: "Move project" });
  fireEvent.click(open);
  const dialog = within(await ui.findByRole("dialog", { name: "Move project?" }));
  const target = await dialog.findByRole("combobox", { name: "To" });
  const move = dialog.getByRole("button", { name: "Move project" });
  expect(move).toHaveProperty("disabled", true);
  fireEvent.change(target, { target: { value: archive.id } });
  await root.updateComplete;
  fireEvent.click(move);
  await ui.findByRole("button", { name: "Prepare working directory" });
  const view = within(ui.getByRole("region", { name: "Working directory" }));
  expect(view.queryByRole("link", { name: "Download project.json" })).toBeNull();
  expect(sent("POST", `${detail}/move`)[0]?.body).toEqual({
    location_id: archive.id,
    source_id: "workshop",
    location_revision: "1",
  });
});

test("an unavailable destination needs a reload and refusals never replace the project's original location", async () => {
  const storage = "/api/projects/storage/destinations";
  const move = `${detail}/move`;
  const { ui, root, route } = fixture({
    routes: { [`GET ${storage}`]: { body: { locations: [{ ...archive, available: false }] } } },
  });
  fireEvent.click(await ui.findByRole("button", { name: "Move project" }));
  const view = within(await ui.findByRole("dialog", { name: "Move project?" }));
  expect((await view.findByRole("alert")).getAttribute("data-error")).toBe("none_available");
  expect(view.getByRole<HTMLOptionElement>("option", { name: "Design archive · Unavailable" }).disabled).toBe(true);
  route(`GET ${storage}`, { body: { locations: [archive] } });
  fireEvent.click(view.getByRole("button", { name: "Try again" }));
  await view.findByRole("option", { name: "Design archive" });
  fireEvent.change(view.getByRole("combobox", { name: "To" }), { target: { value: archive.id } });
  await root.updateComplete;
  route(`POST ${move}`, { status: 503, body: { error: "Verification unavailable" } });
  fireEvent.click(view.getByRole("button", { name: "Move project" }));
  expect((await view.findByRole("alert")).getAttribute("data-error")).toBe("move_request_failed");
  route(`POST ${move}`, { body: { ...project, location_id: "unexpected" } });
  fireEvent.click(view.getByRole("button", { name: "Retry move" }));
  await waitFor(() => expect(view.getByRole("alert").getAttribute("data-error")).toBe("move_unconfirmed"));
  fireEvent.click(view.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(ui.queryByRole("dialog")).toBeNull());
  expect(ui.getByText("Workshop Library", { exact: true }).tagName).toBe("STRONG");
});

test("a conflict requires acknowledgement and posts the original scan generation and base revision", async () => {
  const { ui, root, route, sent } = fixture({
    routes: {
      [`GET ${directoryPath}`]: { body: publication },
      [`POST ${scanPath}`]: { body: scan },
    },
  });
  route(`POST ${applyPath}`, { status: 409 });
  const changes = within(await ui.findByRole("region", { name: "External changes" }));
  const row = within(await changes.findByRole("group", { name: conflict.path }));
  const save = row.getByRole("button", { name: "Save branch" });
  expect(save).toHaveProperty("disabled", true);
  fireEvent.click(row.getByRole("checkbox", { name: "Keep the newer revision and save a branch" }));
  await root.updateComplete;
  fireEvent.click(save);
  expect((await changes.findByRole("alert")).getAttribute("data-error")).toBe("changed");
  expect(sent("POST", applyPath)[0]?.body).toEqual({ generation: 7, location_revision: "1", change: conflict });
  expect(changes.queryByRole("button", { name: "Save branch" })).toBeNull();
});

test("a failed rescan withdraws the previously reviewed write actions", async () => {
  const { ui, route } = fixture({
    routes: {
      [`GET ${directoryPath}`]: { body: publication },
      [`POST ${scanPath}`]: { body: scan },
    },
  });
  const changes = within(await ui.findByRole("region", { name: "External changes" }));
  await changes.findByRole("group", { name: conflict.path });
  expect(ui.queryByRole("button", { name: "Revision policies" })).toBeNull();
  expect(ui.queryByRole("link", { name: "Revision policies" })).toBeNull();
  route(`POST ${scanPath}`, { status: 503 });
  fireEvent.click(changes.getByRole("button", { name: "Scan again" }));
  expect((await changes.findByRole("alert")).getAttribute("data-error")).toBe("offline");
  expect(changes.queryByRole("group", { name: conflict.path })).toBeNull();
  expect(ui.getByRole("link", { name: "Download original" }).getAttribute("href")).toBe(
    `${detail}/revisions/import/original`,
  );
});

test("after a refused edit, rescanning reloads the publication before offering a new decision", async () => {
  const { ui, root, route } = fixture({
    routes: { [`GET ${directoryPath}`]: { body: publication }, [`POST ${scanPath}`]: { body: scan } },
  });
  const changes = within(await ui.findByRole("region", { name: "External changes" }));
  const row = within(await changes.findByRole("group", { name: conflict.path }));
  const check = row.getByRole("checkbox", { name: "Keep the newer revision and save a branch" });
  fireEvent.click(check);
  await root.updateComplete;
  route(`POST ${applyPath}`, { status: 422 });
  const save = row.getByRole<HTMLButtonElement>("button", { name: "Save branch" });
  expect(save.disabled).toBe(false);
  fireEvent.click(save);
  expect((await changes.findByRole("alert")).getAttribute("data-error")).toBe("rejected");
  route(`POST ${scanPath}`, { body: { ...scan, changes: [] } });
  fireEvent.click(changes.getByRole("button", { name: "Scan again" }));
  await changes.findByText("No external changes.");
  expect(changes.queryByRole("button", { name: "Save branch" })).toBeNull();
});

test("a new file with a removed suggested model needs an explicit replacement", async () => {
  const change: ExternalChange = {
    kind: "new",
    path: "Models/extra.obj",
    previous_path: null,
    file_id: null,
    revision_id: null,
    revision_number: null,
    size: 100,
    sha256: "a".repeat(64),
    model_id: "gone",
  };
  const { ui, root, route, sent } = fixture({
    routes: {
      [`GET ${directoryPath}`]: { body: publication },
      [`POST ${scanPath}`]: { body: { ...scan, changes: [change] } },
    },
  });
  const row = within(await ui.findByRole("group", { name: change.path }));
  const save = row.getByRole<HTMLButtonElement>("button", { name: "Add file" });
  expect(save.disabled).toBe(true);
  fireEvent.change(row.getByRole("combobox", { name: "Model" }), { target: { value: "clamp" } });
  await root.updateComplete;
  expect(save.disabled).toBe(false);
  route(`POST ${applyPath}`, () => {
    route(`POST ${scanPath}`, { body: { ...scan, changes: [] } });
    return { body: { file_id: "added", revision_id: "first" } };
  });
  fireEvent.click(save);
  const changes = within(ui.getByRole("region", { name: "External changes" }));
  await changes.findByText("No external changes.");
  expect(changes.queryByRole("group", { name: change.path })).toBeNull();
  expect(sent("POST", applyPath)[0]?.body).toEqual({
    change,
    generation: 7,
    location_revision: "1",
    model_id: "clamp",
  });
});

test("a settled due edit is captured only once even if the publication read returns the same observation", async () => {
  const change = { ...conflict, kind: "modified" };
  const { ui, route, sent } = fixture({
    routes: {
      [`GET ${directoryPath}`]: { body: publication },
      [`POST ${scanPath}`]: {
        body: { ...scan, changes: [change], capture: { revision: "enabled", paths: [change.path] } },
      },
    },
  });
  route(`POST ${applyPath}`, { body: { file_id: "part", revision_id: "replacement" } });
  const changes = within(await ui.findByRole("region", { name: "External changes" }));
  await waitFor(() =>
    expect(sent("POST", applyPath).map(({ body }) => body)).toEqual([
      { change, generation: 7, location_revision: "1", automatic: "enabled" },
    ]),
  );
  const scanAgain = changes.getByRole<HTMLButtonElement>("button", { name: "Scan again" });
  await waitFor(() => expect(scanAgain.disabled).toBe(false));
  route(`POST ${scanPath}`, { body: { ...scan, changes: [] } });
  fireEvent.click(scanAgain);
  await changes.findByText("No external changes.");
  expect(sent("POST", applyPath)).toHaveLength(1);
});

test("automatic scans pause in a hidden tab and recheck working copies when the page is visible", async () => {
  const { ui, route, sent } = fixture({ routes: { [`GET ${directoryPath}`]: { body: publication } } });
  const first = Promise.withResolvers<{ body: unknown }>();
  const edited = { ...conflict, kind: "modified" };
  const report = { ...scan, changes: [edited], capture: { revision: "policy", paths: [] } };
  route(`POST ${scanPath}`, () => first.promise);
  const changes = within(await ui.findByRole("region", { name: "External changes" }));
  const simulatedVisibility = Object.getOwnPropertyDescriptor(document, "hidden");
  let hidden = false;
  Object.defineProperty(document, "hidden", { configurable: true, get: () => hidden });
  jest.useFakeTimers();
  try {
    route(`POST ${scanPath}`, { body: report });
    first.resolve({ body: report });
    await changes.findByRole("group", { name: edited.path });
    // A delayed automatic check is armed once the current observation has been read.
    jest.advanceTimersByTime(0);
    await waitFor(() =>
      expect(changes.getByRole<HTMLButtonElement>("button", { name: "Scan again" }).disabled).toBe(false),
    );
    const reads = sent("POST", scanPath).length;
    hidden = true;
    document.dispatchEvent(new Event("visibilitychange"));
    jest.advanceTimersByTime(60_000);
    expect(sent("POST", scanPath)).toHaveLength(reads);
    hidden = false;
    document.dispatchEvent(new Event("visibilitychange"));
    await waitFor(() => expect(sent("POST", scanPath)).toHaveLength(reads + 1));
    await changes.findByRole("group", { name: edited.path });
    jest.advanceTimersByTime(60_000);
    await waitFor(() => expect(sent("POST", scanPath)).toHaveLength(reads + 2));
    expect(sent("POST", applyPath)).toHaveLength(0);
  } finally {
    jest.useRealTimers();
    if (simulatedVisibility) Object.defineProperty(document, "hidden", simulatedVisibility);
    else Reflect.deleteProperty(document, "hidden");
  }
});

test("a pending working copy gets one follow-up and no premature save", async () => {
  const change: ExternalChange = {
    kind: "pending",
    path: "waiting.obj",
    previous_path: null,
    file_id: null,
    revision_id: null,
    revision_number: null,
    size: 0,
    sha256: null,
    model_id: null,
  };
  const { ui, route, sent } = fixture({
    routes: { [`GET ${directoryPath}`]: { body: publication } },
  });
  // Install the controllable clock before the scan answer can schedule the follow-up.
  const first = Promise.withResolvers<{ body: unknown }>();
  route(`POST ${scanPath}`, () => first.promise);
  await ui.findByRole("region", { name: "External changes" });
  jest.useFakeTimers();
  try {
    first.resolve({ body: { ...scan, changes: [change] } });
    const row = within(await ui.findByRole("group", { name: change.path }));
    expect(row.queryByRole("button")).toBeNull();
    route(`POST ${scanPath}`, { body: { ...scan, changes: [] } });
    jest.advanceTimersByTime(3000);
  } finally {
    jest.useRealTimers();
  }
  await ui.findByText("No external changes.");
  expect(ui.queryByRole("group", { name: change.path })).toBeNull();
  expect(sent("POST", applyPath)).toEqual([]);
});

test("a proposed move keeps the logical file and refuses a receipt that claims a different revision", async () => {
  const change = { ...conflict, kind: "renamed", previous_path: conflict.path, path: "Models/Clamp/new-name.obj" };
  const { ui, route } = fixture({
    routes: {
      [`GET ${directoryPath}`]: { body: publication },
      [`POST ${scanPath}`]: { body: { ...scan, changes: [change] } },
      [`POST ${applyPath}`]: { body: { file_id: "part", revision_id: "different" } },
    },
  });
  const changes = within(await ui.findByRole("region", { name: "External changes" }));
  const row = within(await changes.findByRole("group", { name: change.path }));
  fireEvent.click(row.getByRole("button", { name: "Confirm move" }));
  expect((await changes.findByRole("alert")).getAttribute("data-error")).toBe("unconfirmed");
  expect(changes.queryByRole("button", { name: "Confirm move" })).toBeNull();
  route(`POST ${scanPath}`, { body: { ...scan, changes: [] } });
  fireEvent.click(changes.getByRole("button", { name: "Scan again" }));
  await changes.findByText("No external changes.");
});

test.each([
  { ...conflict, path: "../outside.obj" },
  { ...conflict, sha256: null },
  { ...conflict, revision_number: 0 },
])("malformed scan rows cannot offer a write action", async (change) => {
  const { ui } = fixture({
    routes: {
      [`GET ${directoryPath}`]: { body: publication },
      [`POST ${scanPath}`]: { body: { ...scan, changes: [change] } },
    },
  });
  const changes = within(await ui.findByRole("region", { name: "External changes" }));
  expect((await changes.findByRole("alert")).getAttribute("data-error")).toBe("unconfirmed");
  expect(changes.queryByRole("button", { name: "Save branch" })).toBeNull();
});
