import { afterEach, expect, test } from "bun:test";
import { fireEvent, within } from "@testing-library/dom";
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
