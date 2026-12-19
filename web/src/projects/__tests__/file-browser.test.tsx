import { expect, test } from "bun:test";
import { act, screen, waitFor, within } from "@testing-library/react";
import { detail, endpoint, history, mesh, openProject, ready } from "./directory-fixtures";

const child = { ...mesh, id: "second", file_name: "wide.obj", parent_revision_id: mesh.id, pinned: true };
const latest = { ...child, id: "third", file_name: "thin.obj", pinned: false, size: 2300 };
const part = { ...history.files[1], revisions: [mesh, child, latest] };
const output = {
  ...mesh,
  id: "slice",
  file_name: "print.gcode",
  derivation: { revision_ids: [child.id], tool: "Workshop slicer", settings: null },
};
const slice = { id: "job", file_name: output.file_name, kind: "sliced", model_id: null, revisions: [output] };
const files = { ...history, generation: 7, files: [history.files[0], part, slice] };
const publication = {
  ...ready,
  location_revision: "1",
  generation: 7,
  files: [
    { id: "plate", revision_id: "import", path: "Plates/assembly.3mf" },
    { id: "part", revision_id: "third", path: "Models/Clamp/working.obj" },
    { id: "job", revision_id: "slice", path: "Sliced/print.gcode" },
  ],
};

async function browser() {
  return within(await screen.findByRole("navigation", { name: "File browser" }));
}

const group = (name: string) => screen.queryByRole("group", { name });

test("the file browser finds past names without replacing the file's latest revision", async () => {
  const { user, api } = openProject({ body: publication }, false, files);
  const nav = await browser();
  expect(screen.getByText("5 revisions")).toBeTruthy();
  expect(screen.getByText("6.3 kB")).toBeTruthy();
  const search = nav.getByRole("searchbox", { name: "Find files" });
  await user.type(search, "WIDE");
  expect(nav.getByRole("button", { name: /thin\.obj/ })).toBeTruthy();
  expect(group("wide.obj, revision 2")).toBeTruthy();
  expect(group("print.gcode, revision 1")).toBeNull();
  await user.clear(search);
  await user.type(search, "not here");
  expect(nav.getByText("No matching files")).toBeTruthy();
  await user.click(nav.getByRole("button", { name: "Clear filters" }));
  expect(group("print.gcode, revision 1")).toBeTruthy();
  expect(api.sent("GET", `${detail}/files`)).toHaveLength(1);
  expect(api.sent("GET", endpoint)).toHaveLength(1);
  expect(api.sent("GET", `${detail}/revisions/third/original`)).toHaveLength(0);
});

test("folders reflect the published name, not the upload name, and distinguish equal names", async () => {
  const copy = { ...part, id: "copy", revisions: [{ ...latest, id: "another", parent_revision_id: null }] };
  const paths = [...publication.files, { id: "copy", revision_id: "another", path: "Models/Clamp/thin~2.obj" }];
  const { user } = openProject({ body: { ...publication, files: paths } }, false, {
    ...files,
    files: [...files.files, copy],
  });
  const nav = await browser();
  await user.click(await nav.findByRole("button", { name: "Folders" }));
  const folder = within(nav.getByRole("group", { name: "Models/Clamp" }));
  await user.click(folder.getByRole("button", { name: /working\.obj/ }));
  expect(screen.getByText("Models/Clamp/working.obj")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Download thin.obj, revision 3" }).getAttribute("href")).toBe(
    `${detail}/revisions/third/original`,
  );
  expect(group("wide.obj, revision 2")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Show all 3 revisions" }));
  expect(group("wide.obj, revision 2")).toBeTruthy();
  expect(group("thin.obj, revision 1")).toBeNull();
  await user.click(folder.getByRole("button", { name: /thin~2\.obj/ }));
  expect(group("thin.obj, revision 1")).toBeTruthy();
  expect(group("thin.obj, revision 3")).toBeNull();
  await user.click(nav.getByRole("button", { name: "All files" }));
  expect(group("thin.obj, revision 3")).toBeTruthy();
});

test("a focused file opens at its latest save and the revision map reveals its actual parent", async () => {
  const { user } = openProject({ body: publication }, true, files);
  const nav = await browser();
  await user.click(nav.getByRole("button", { name: /thin\.obj/ }));
  expect(group("clip.obj, revision 1")).toBeNull();
  expect(screen.getByRole("button", { name: "Save revision from thin.obj, revision 3" })).toBeTruthy();
  expect(screen.getByText("Revision 3 · From revision 1")).toBeTruthy();
  act(() => {
    window.history.replaceState(null, "", "#revision-clip");
    window.dispatchEvent(new Event("hashchange"));
  });
  await waitFor(() => expect(document.activeElement?.id).toBe("revision-clip"));
  expect(screen.getByRole("button", { name: "Save revision from clip.obj, revision 1" })).toBeTruthy();
});

test.each([
  { ...publication, ready: false },
  { ...publication, generation: 6 },
  { ...publication, location_revision: "earlier" },
  { ...publication, files: [{ id: "part", revision_id: "second", path: "Private/old.obj" }] },
  { ...publication, files: [{ id: "part", revision_id: "third", path: "../Private/unsafe.obj" }] },
])("a pending or mismatched publication never supplies a working path", async (body) => {
  openProject({ body }, false, files);
  const nav = await browser();
  await screen.findByRole("region", { name: "Working directory" });
  expect(nav.queryByRole("button", { name: "Folders" })).toBeNull();
  expect(screen.queryByText(/Private\/|working\.obj/)).toBeNull();
  expect(group("thin.obj, revision 3")).toBeTruthy();
});

test("branch and pin filters preserve both tips and exact links to files outside the filter", async () => {
  const { user } = openProject({ body: publication }, false, files);
  const nav = await browser();
  await user.click(nav.getByRole("button", { name: "Pinned" }));
  expect(group("print.gcode, revision 1")).toBeNull();
  await user.click(nav.getByRole("button", { name: "Branched" }));
  const map = within(screen.getByRole("navigation", { name: "Revision map for clip.obj" }));
  expect(map.getByRole("link", { name: /Revision 2.*from 1.*tip.*pinned/i }).getAttribute("href")).toBe(
    "#revision-second",
  );
  expect(map.getByRole("link", { name: /Revision 3.*from 1.*tip/i })).toBeTruthy();
  const second = group("wide.obj, revision 2");
  if (!second) throw new Error("Missing branch");
  expect(
    within(second)
      .getByRole("link", { name: /print\.gcode/ })
      .getAttribute("href"),
  ).toBe("#revision-slice");
  act(() => {
    window.history.replaceState(null, "", "#revision-slice");
    window.dispatchEvent(new Event("hashchange"));
  });
  await waitFor(() => expect(document.activeElement?.id).toBe("revision-slice"));
  expect(group("print.gcode, revision 1")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Add file" })).toBeNull();
});

test("model groups can collapse and a file kind filter never changes the model assignment", async () => {
  const { user, api } = openProject({ status: 404 }, true, files);
  const nav = await browser();
  const clamp = nav.getByRole("button", { name: "Clamp" });
  await user.click(clamp);
  expect(nav.queryByRole("button", { name: /thin\.obj/ })).toBeNull();
  await user.click(clamp);
  expect(nav.getByRole("button", { name: /thin\.obj/ })).toBeTruthy();
  await user.click(nav.getByText("Type"));
  await user.click(nav.getByRole("button", { name: "mesh" }));
  expect(group("assembly.3mf, revision 1")).toBeNull();
  expect(screen.getByRole<HTMLSelectElement>("combobox", { name: "Model for clip.obj" }).value).toBe("clamp");
  expect(api.sent("PUT", `${detail}/files/part/model`)).toHaveLength(0);
  await user.click(nav.getByRole("button", { name: "mesh" }));
  expect(group("assembly.3mf, revision 1")).toBeTruthy();
});

test("a delayed hash notification leaves focus on the control but an explicit revisit refocuses the row", async () => {
  openProject({ status: 404 }, true, files);
  await browser();
  const previous = window.location.href;
  const revisit = () => window.dispatchEvent(new Event("hashchange"));
  act(() => {
    window.history.replaceState(null, "", "#revision-third");
    revisit();
  });
  const pin = screen.getByRole("button", { name: "Pin thin.obj, revision 3" });
  pin.focus();
  act(() => {
    window.dispatchEvent(new window.HashChangeEvent("hashchange", { oldURL: previous, newURL: window.location.href }));
  });
  expect(document.activeElement === pin).toBe(true);
  act(() => {
    revisit();
  });
  expect(document.activeElement === group("thin.obj, revision 3")).toBe(true);
});

test("refreshing a linked revision after pinning does not move focus away from the control", async () => {
  const { api, user } = openProject({ status: 404 }, true, files);
  await browser();
  act(() => {
    window.history.replaceState(null, "", "#revision-third");
    window.dispatchEvent(new Event("hashchange"));
  });
  expect(document.activeElement?.id).toBe("revision-third");
  api.route(`PUT ${detail}/revisions/third/pin`, { body: { pinned: true } });
  const pinned = { ...part, revisions: [mesh, child, { ...latest, pinned: true }] };
  api.route(`GET ${detail}/files`, { body: { ...files, files: [history.files[0], pinned, slice] } });
  await user.click(screen.getByRole("button", { name: "Pin thin.obj, revision 3" }));
  const control = await screen.findByRole("button", { name: "Unpin thin.obj, revision 3" });
  expect(document.activeElement?.getAttribute("aria-label")).toBe(control.getAttribute("aria-label"));
});

test("Open in history focuses the chosen input even when it is already in the URL", async () => {
  const { user } = openProject({ body: publication }, false, files);
  await browser();
  window.history.replaceState(null, "", "#revision-second");
  await user.click(screen.getByRole("button", { name: "Trace print.gcode, revision 1" }));
  const dialog = within(screen.getByRole("dialog", { name: "Revision lineage" }));
  await user.click(dialog.getByRole("button", { name: /Follow .*wide\.obj, revision 2/ }));
  await user.click(dialog.getByRole("button", { name: "Open in history" }));
  expect(document.activeElement?.id).toBe("revision-second");
});

test("files in the root do not share a group with a real folder called Project root", async () => {
  const paths = [
    publication.files[0],
    { ...publication.files[1], path: "working.obj" },
    { ...publication.files[2], path: "Project root/print.gcode" },
  ];
  const { user } = openProject({ body: { ...publication, files: paths } }, false, files);
  const nav = await browser();
  await user.click(await nav.findByRole("button", { name: "Folders" }));
  const root = within(nav.getByRole("group", { name: "/" }));
  expect(root.getByRole("button", { name: /working\.obj/ })).toBeTruthy();
  expect(root.queryByRole("button", { name: /print\.gcode/ })).toBeNull();
  expect(nav.getByRole("group", { name: "Project root" })).toBeTruthy();
});
