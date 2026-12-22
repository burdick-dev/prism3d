import { expect, test } from "bun:test";
import { act, screen, within } from "@testing-library/react";
import { nth } from "../../__tests__/items";
import { detail, history, mesh, openProject, project } from "./directory-fixtures";
import { archive, storagePath, workshop } from "./fixtures";

const first = { ...mesh, session: 1, pinned: false, retention: "kept", automatic: false };
const edit = {
  ...first,
  id: "edit",
  parent_revision_id: first.id,
  origin: "external",
  saved_by: null,
  automatic: true,
  retention: "outside",
};
const branch = { ...edit, session: 3, id: "branch", automatic: false, pinned: true, retention: "protected" };
const plate = nth(history.files, 0);
const imported = {
  ...plate,
  revisions: [
    {
      ...plate.revisions[0],
      session: null,
      pinned: false,
      retention: "protected",
      automatic: false,
      derivation: { revision_ids: ["edit"], tool: null, settings: null },
    },
  ],
};

function files(pinned = false) {
  const second = pinned ? { ...edit, pinned, retention: "protected" } : edit;
  return { ...history, files: [imported, { ...history.files[1], revisions: [first, second, branch] }] };
}

test("readers see the reported sessions without losing branch numbers, exact inputs or downloads", async () => {
  openProject({ status: 404 }, false, files());
  const session = within(await screen.findByRole("group", { name: "Session from revision 1" }));
  expect(session.getByText("Retention preview: Kept")).toBeTruthy();
  const second = within(session.getByRole("group", { name: "clip.obj, revision 2" }));
  expect(second.getByText("External edit")).toBeTruthy();
  expect(second.getByText("Captured automatically")).toBeTruthy();
  expect(second.getByText("Retention preview: Outside policy")).toBeTruthy();
  expect(second.getByRole("link", { name: "Download clip.obj, revision 2" }).getAttribute("href")).toBe(
    `${detail}/revisions/edit/original`,
  );
  const input = screen.getByRole("link", { name: "Clamp · clip.obj, revision 2" });
  expect(input.getAttribute("href")).toBe("#revision-edit");
  const next = within(screen.getByRole("group", { name: "Session from revision 3" }));
  expect(next.getByText("Revision 3 · From revision 1")).toBeTruthy();
  expect(next.getByText("Retention preview: Protected")).toBeTruthy();
  expect(next.getByText("Pinned")).toBeTruthy();
  expect(next.queryByText("Captured automatically")).toBeNull();
  expect(screen.getByRole("link", { name: "Download 3MF" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /pin |revision policies/i })).toBeNull();
});

test.each(["cached", "in-flight"])("moving replaces %s history with the destination policy", async (read) => {
  const { user, api } = openProject({ status: 404 }, true, files());
  const stale = Promise.withResolvers<{ body: unknown }>();
  if (read === "in-flight") {
    api.route(`GET ${detail}/files`, () => stale.promise);
    await screen.findByText("Loading project files…");
  } else {
    await screen.findByText("Retention preview: Outside policy");
    expect(screen.getByRole("group", { name: "Session from revision 1" })).toBeTruthy();
  }
  api.route(`GET ${storagePath}`, { body: { locations: [workshop, archive] } });
  api.route(`POST ${detail}/move`, {
    body: { ...project, location_id: archive.id, location_name: archive.name, location_revision: "2" },
  });
  const revisions = [first, { ...edit, retention: "kept" }, branch].map((revision) => ({ ...revision, session: null }));
  api.route(`GET ${detail}/files`, { body: { ...history, files: [imported, { ...history.files[1], revisions }] } });
  await user.click(screen.getByRole("button", { name: "Move project" }));
  const dialog = within(screen.getByRole("dialog"));
  await user.selectOptions(await dialog.findByRole("combobox", { name: "To" }), archive.id);
  await user.click(dialog.getByRole("button", { name: "Move project" }));
  await screen.findByText(archive.name);
  await act(async () => stale.resolve({ body: files() }));
  const second = within(await screen.findByRole("group", { name: "clip.obj, revision 2" }));
  expect(second.queryByText("Retention preview: Kept")).toBeTruthy();
  expect(screen.queryByRole("group", { name: /Session from revision/ })).toBeNull();
});

test("writers can pin and unpin an exact revision and see the updated preview", async () => {
  const { user, api } = openProject({ status: 404 }, true, files());
  const row = within(await screen.findByRole("group", { name: "clip.obj, revision 2" }));
  const path = `${detail}/revisions/edit/pin`;
  const pin = { name: "Pin clip.obj, revision 2" };
  api.route(`PUT ${path}`, { body: { pinned: true } });
  api.route(`GET ${detail}/files`, { body: files(true) });
  await user.click(row.getByRole("button", pin));
  expect(await row.findByText("Retention preview: Protected")).toBeTruthy();
  expect(nth(api.sent("PUT", path), 0).body).toEqual({ pinned: true });
  api.route(`PUT ${path}`, { body: { pinned: false } });
  api.route(`GET ${detail}/files`, { body: files() });
  await user.click(row.getByRole("button", { name: "Unpin clip.obj, revision 2" }));
  expect(await row.findByText("Retention preview: Outside policy")).toBeTruthy();
  expect(nth(api.sent("PUT", path), 1).body).toEqual({ pinned: false });
  expect(row.getByRole("button", pin)).toBeTruthy();
});

test("a mismatched pin receipt leaves the writer an error and a usable retry", async () => {
  const { user, api } = openProject({ status: 404 }, true, files());
  api.route(`PUT ${detail}/revisions/import/pin`, { body: { pinned: false } });
  const pin = { name: "Pin assembly.3mf, revision 1" };
  await user.click(await screen.findByRole("button", pin));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("pin_unconfirmed");
  expect(screen.getByRole<HTMLButtonElement>("button", pin).disabled).toBe(false);
});

test("a confirmed pin survives a failed refresh without showing a contradictory preview", async () => {
  const { user, api } = openProject({ status: 404 }, true, files());
  const row = within(await screen.findByRole("group", { name: "clip.obj, revision 2" }));
  api.route(`PUT ${detail}/revisions/edit/pin`, { body: { pinned: true } });
  api.route(`GET ${detail}/files`, { status: 503 });
  await user.click(row.getByRole("button", { name: "Pin clip.obj, revision 2" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("refresh_failed");
  expect(row.getByText("Pinned")).toBeTruthy();
  expect(row.queryByText("Retention preview: Outside policy")).toBeNull();
  expect(row.getByRole("button", { name: "Unpin clip.obj, revision 2" })).toBeTruthy();
});

test("recording an input clears its stale retention preview when the history refresh fails", async () => {
  const { user, api } = openProject({ status: 404 }, true, { ...history, files: [plate, files().files[1]] });
  await screen.findByText("Retention preview: Outside policy");
  api.route(`PUT ${detail}/revisions/import/inputs`, { body: { revision_ids: ["edit"], tool: null, settings: null } });
  api.route(`GET ${detail}/files`, { status: 503 });
  await user.click(screen.getByRole("button", { name: "Record inputs for assembly.3mf, revision 1" }));
  const dialog = within(screen.getByRole("dialog"));
  const input = { name: "Clamp · clip.obj, revision 2" };
  await user.click(dialog.getByRole("checkbox", input));
  await user.click(dialog.getByRole("button", { name: "Record inputs" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("refresh_failed");
  expect(screen.getByRole("link", input)).toBeTruthy();
  expect(screen.queryAllByText("Retention preview: Outside policy")).toHaveLength(0);
  expect(screen.getByText("Retention preview: Kept")).toBeTruthy();
});

test("legacy files offer no pin controls or speculative retention information", async () => {
  openProject({ status: 404 });
  await screen.findByRole("group", { name: "clip.obj, revision 1" });
  expect(screen.queryByRole("button", { name: /^pin /i })).toBeNull();
  expect(screen.queryByText(/Retention preview/)).toBeNull();
  expect(screen.queryByText(/Session from revision/)).toBeNull();
});
