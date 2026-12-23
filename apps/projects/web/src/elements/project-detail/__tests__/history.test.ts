import { afterEach, expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { cleanupProjectsFixture } from "../../../screen/__tests__/fixture";
import {
  branch,
  detail,
  directoryPath,
  fixture,
  hash,
  history,
  mesh,
  part,
  project,
  publication,
  setText,
} from "./fixture";

afterEach(cleanupProjectsFixture);

test("search finds an earlier saved name but selection opens the latest revision", async () => {
  const { ui, root } = fixture({ record: { ...project, can_move: false } });
  const browser = within(await ui.findByRole("navigation", { name: "File browser" }));
  setText(browser.getByRole("searchbox", { name: "Find files" }), "WIDE");
  await root.updateComplete;
  expect(ui.queryByRole("group", { name: "job.gcode, revision 1" })).toBeNull();
  fireEvent.click(browser.getByRole("button", { name: /thin\.obj/ }));
  await root.updateComplete;
  expect(ui.queryByRole("group", { name: "wide.obj, revision 2" })).toBeNull();
  expect(ui.getByRole("link", { name: "Download thin.obj, revision 3" }).getAttribute("href")).toBe(
    `${detail}/revisions/thin/original`,
  );
  fireEvent.click(ui.getByRole("button", { name: "Show all 3 revisions" }));
  await ui.findByRole("group", { name: "wide.obj, revision 2" });
});

test("a history fragment reveals a filtered older revision and focuses the exact row", async () => {
  const { ui, root } = fixture({ record: { ...project, can_move: false } });
  const browser = within(await ui.findByRole("navigation", { name: "File browser" }));
  setText(browser.getByRole("searchbox", { name: "Find files" }), "job.gcode");
  await root.updateComplete;
  expect(ui.queryByRole("group", { name: "wide.obj, revision 2" })).toBeNull();
  hash("#revision-wide");
  const row = await ui.findByRole("group", { name: "wide.obj, revision 2" });
  expect(document.activeElement === row).toBe(true);
  expect(browser.getByRole<HTMLInputElement>("searchbox", { name: "Find files" }).value).toBe("");
  expect(
    within(row)
      .getByRole("link", { name: /job\.gcode/ })
      .getAttribute("href"),
  ).toBe("#revision-slice");
});

test("an invalid escape in a saved fragment leaves file browsing available, and an unavailable revision is announced", async () => {
  const { ui, root } = fixture({ path: "/library/bracket#revision-%c0" });
  const files = await ui.findByRole("region", { name: "Files" });
  expect(within(files).queryByRole("alert")).toBeNull();
  hash("#revision-missing");
  expect((await within(files).findByRole("alert")).getAttribute("data-error")).toBe("revision_unavailable");
  hash("#revision-wide");
  const row = await within(files).findByRole("group", { name: "wide.obj, revision 2" });
  await root.updateComplete;
  expect(document.activeElement).toBe(row);
  const browser = within(ui.getByRole("navigation", { name: "File browser" }));
  setText(browser.getByRole("searchbox", { name: "Find files" }), "job.gcode");
  await waitFor(() => expect(document.location.hash).toBe(""));
  expect(within(files).queryByRole("alert")).toBeNull();
});

test("a model deep link can focus an empty group, and a duplicate native event does not refocus it", async () => {
  const { ui } = fixture({ path: "/library/bracket#model-empty" });
  const group = await ui.findByRole("region", { name: "Empty model" });
  expect(document.activeElement === group).toBe(true);
  const filter = ui.getByRole("searchbox", { name: "Find files" });
  filter.focus();
  hash("#model-empty", true);
  expect(document.activeElement === filter).toBe(true);
});

test("folder grouping is driven by the verified publication, not uploaded filenames", async () => {
  const { ui } = fixture({
    record: { ...project, can_move: false },
    routes: { [`GET ${directoryPath}`]: { body: publication } },
  });
  const browser = within(await ui.findByRole("navigation", { name: "File browser" }));
  fireEvent.click(await browser.findByRole("button", { name: "Folders" }));
  const folder = within(await browser.findByRole("group", { name: "Models/Clamp" }));
  fireEvent.click(folder.getByRole("button", { name: /working\.obj/ }));
  await ui.findByRole("button", { name: "Show all 3 revisions" });
  expect(ui.getByRole("link", { name: "Download thin.obj, revision 3" }).getAttribute("href")).toBe(
    `${detail}/revisions/thin/original`,
  );
});

test("a mismatched publication cannot replace model grouping with paths", async () => {
  const { ui } = fixture({
    record: { ...project, can_move: false },
    routes: {
      [`GET ${directoryPath}`]: { body: { ...publication, generation: 6 } },
    },
  });
  await ui.findByRole("region", { name: "Working directory" });
  const browser = within(await ui.findByRole("navigation", { name: "File browser" }));
  expect(browser.queryByRole("button", { name: "Folders" })).toBeNull();
  expect(browser.getByRole("group", { name: "Clamp" })).toBeInstanceOf(HTMLElement);
});

test("a confirmed reassignment moves the entire file even when history refresh fails", async () => {
  const { ui, route, sent } = fixture();
  const group = within(await ui.findByRole("region", { name: "Clamp" }));
  route(`PUT ${detail}/files/part/model`, () => {
    route(`GET ${detail}/files`, { status: 503 });
    return { body: { file_id: "part", model_id: "empty" } };
  });
  fireEvent.change(group.getByRole("combobox", { name: "Model for clip.obj" }), { target: { value: "empty" } });
  const destination = within(ui.getByRole("region", { name: "Empty model" }));
  await destination.findByRole("group", { name: "wide.obj, revision 2" });
  await waitFor(() => expect(ui.getByRole("alert").getAttribute("data-error")).toBe("refresh_failed"));
  expect(destination.getByRole<HTMLSelectElement>("combobox", { name: "Model for clip.obj" }).value).toBe("empty");
  expect(sent("PUT", `${detail}/files/part/model`)[0]?.body).toEqual({ model_id: "empty" });
});

test("the create model dialog keeps a rejected name editable and focuses the invoking action on success", async () => {
  const { ui, root, route } = fixture();
  const open = await ui.findByRole("button", { name: "New model" });
  route(`POST ${detail}/models`, { status: 409, body: { error: "Duplicate name" } });
  fireEvent.click(open);
  const dialog = within(await ui.findByRole("dialog", { name: "New model" }));
  const name = dialog.getByRole<HTMLInputElement>("textbox", { name: "Model name" });
  setText(name, "Clamp");
  const save = dialog.getByRole("button", { name: "Create model" });
  await root.updateComplete;
  expect(save).toHaveProperty("disabled", false);
  fireEvent.click(save);
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  expect(name.value).toBe("Clamp");
  route(`POST ${detail}/models`, () => {
    const next = { id: "extra", name: "Extra" };
    route(`GET ${detail}/files`, { body: { ...history, models: [...(history.models ?? []), next] } });
    return { status: 201, body: next };
  });
  setText(name, " Extra ");
  await root.updateComplete;
  fireEvent.click(save);
  await ui.findByRole("region", { name: "Extra" });
  await waitFor(() => expect(document.activeElement === open).toBe(true));
});

test("pinning a branch with a confirmed receipt preserves its exact ID across a failed refresh", async () => {
  const { ui, route, sent } = fixture();
  const row = within(await ui.findByRole("group", { name: "wide.obj, revision 2" }));
  route(`PUT ${detail}/revisions/${branch.id}/pin`, () => {
    route(`GET ${detail}/files`, { status: 503 });
    return { body: { pinned: true } };
  });
  fireEvent.click(row.getByRole("button", { name: "Pin wide.obj, revision 2" }));
  await row.findByRole("button", { name: "Unpin wide.obj, revision 2" });
  expect(sent("PUT", `${detail}/revisions/wide/pin`)[0]?.body).toEqual({ pinned: true });
  expect(row.getByRole("link", { name: "Download wide.obj, revision 2" }).getAttribute("href")).toBe(
    `${detail}/revisions/wide/original`,
  );
});

test("recording inputs excludes the target's whole file and records a different exact revision", async () => {
  const { ui, root, route, sent } = fixture();
  const button = await ui.findByRole("button", { name: "Record inputs for clip.obj, revision 1" });
  const inputs = { revision_ids: ["import"], tool: "Workshop CAD", settings: null };
  route(`PUT ${detail}/revisions/${mesh.id}/inputs`, () => {
    route(`GET ${detail}/files`, {
      body: {
        ...history,
        files: history.files.map((file) =>
          file.id === part.id
            ? {
                ...file,
                revisions: file.revisions.map((revision) =>
                  revision.id === mesh.id ? { ...revision, derivation: inputs } : revision,
                ),
              }
            : file,
        ),
      },
    });
    return { body: inputs };
  });
  fireEvent.click(button);
  const dialog = within(await ui.findByRole("dialog", { name: "Record inputs" }));
  expect(dialog.queryByRole("checkbox", { name: /thin\.obj/ })).toBeNull();
  fireEvent.click(dialog.getByRole("checkbox", { name: /plate\.3mf/ }));
  setText(await dialog.findByRole("textbox", { name: "Tool" }), "Workshop CAD");
  await root.updateComplete;
  fireEvent.click(dialog.getByRole("button", { name: "Record inputs" }));
  const row = within(ui.getByRole("group", { name: "clip.obj, revision 1" }));
  expect((await row.findByRole("link", { name: /plate\.3mf/ })).getAttribute("href")).toBe("#revision-import");
  expect(sent("PUT", `${detail}/revisions/clip/inputs`)[0]?.body).toEqual(inputs);
});

test("input settings reject an oversized draft instead of recording incomplete inputs", async () => {
  const { ui, root, sent } = fixture();
  fireEvent.click(await ui.findByRole("button", { name: "Record inputs for clip.obj, revision 1" }));
  const dialog = within(await ui.findByRole("dialog", { name: "Record inputs" }));
  fireEvent.click(dialog.getByRole("checkbox", { name: /plate\.3mf/ }));
  setText(await dialog.findByRole("textbox", { name: "Settings" }), "x".repeat(1025));
  await root.updateComplete;
  expect(dialog.getByRole("alert").getAttribute("data-error")).toBe("settings_too_long");
  expect(dialog.getByRole<HTMLButtonElement>("button", { name: "Record inputs" }).disabled).toBe(true);
  expect(sent("PUT", `${detail}/revisions/clip/inputs`)).toEqual([]);
});

test("native cancellation closes an idle model dialog without saving and restores focus", async () => {
  const { ui, sent } = fixture();
  const button = await ui.findByRole("button", { name: "New model" });
  fireEvent.click(button);
  const dialog = await ui.findByRole("dialog", { name: "New model" });
  expect(fireEvent(dialog, new Event("cancel", { cancelable: true }))).toBe(false);
  await waitFor(() => expect(ui.queryByRole("dialog")).toBeNull());
  expect(document.activeElement).toBe(button);
  expect(sent("POST", `${detail}/models`)).toEqual([]);
});

test("a competing recorded-input write shows the committed inputs rather than letting the open form overwrite them", async () => {
  const { ui, root, route } = fixture();
  const button = await ui.findByRole("button", { name: "Record inputs for clip.obj, revision 1" });
  fireEvent.click(button);
  const dialog = within(await ui.findByRole("dialog", { name: "Record inputs" }));
  fireEvent.click(dialog.getByRole("checkbox", { name: /plate\.3mf/ }));
  route(`PUT ${detail}/revisions/${mesh.id}/inputs`, () => {
    route(`GET ${detail}/files`, {
      body: {
        ...history,
        files: history.files.map((file) =>
          file.id !== part.id
            ? file
            : {
                ...file,
                revisions: file.revisions.map((item) =>
                  item.id !== mesh.id
                    ? item
                    : {
                        ...item,
                        derivation: { revision_ids: ["import"], tool: "Another editor", settings: "Strong" },
                      },
                ),
              },
        ),
      },
    });
    return { status: 409 };
  });
  await root.updateComplete;
  fireEvent.click(dialog.getByRole("button", { name: "Record inputs" }));
  await waitFor(() => expect(dialog.getByRole("alert").getAttribute("data-error")).toBe("already_recorded"));
  expect(dialog.queryByRole("button", { name: "Record inputs" })).toBeNull();
  fireEvent.click(dialog.getByRole("button", { name: "Close" }));
  expect(ui.queryByRole("dialog")).toBeNull();
});

test("a revision copied from another project links back to that exact revision", async () => {
  const files = history.files.map((file) =>
    file.id !== part.id
      ? file
      : {
          ...file,
          revisions: file.revisions.map((item) =>
            item.id !== mesh.id
              ? item
              : {
                  ...item,
                  source_revision: { project_id: "previous-project", revision_id: "old/save" },
                },
          ),
        },
  );
  const { ui } = fixture({ files: { ...history, files } });
  const row = within(await ui.findByRole("group", { name: "clip.obj, revision 1" }));
  expect(row.getByRole("link", { name: "View source revision" }).getAttribute("href")).toBe(
    "/library/previous-project#revision-old%2Fsave",
  );
});

test("a confirmed rename keeps file identity and rejects a response for a different model", async () => {
  const { ui, root, route } = fixture();
  const group = within(await ui.findByRole("region", { name: "Clamp" }));
  fireEvent.click(group.getByRole("button", { name: /Rename/ }));
  const view = within(await ui.findByRole("dialog", { name: "Rename model" }));
  const input = view.getByRole<HTMLInputElement>("textbox", { name: "Model name" });
  expect(input.value).toBe("Clamp");
  setText(input, "Mount");
  await root.updateComplete;
  route(`PUT ${detail}/models/clamp`, { body: { id: "different", name: "Mount" } });
  fireEvent.click(view.getByRole("button", { name: "Save name" }));
  expect((await view.findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  expect(ui.queryByRole("region", { name: "Mount" })).toBeNull();
  route(`PUT ${detail}/models/clamp`, () => {
    route(`GET ${detail}/files`, { status: 503 });
    return { body: { id: "clamp", name: "Mount" } };
  });
  fireEvent.click(view.getByRole("button", { name: "Save name" }));
  const renamed = within(await ui.findByRole("region", { name: "Mount" }));
  expect(renamed.getByRole("link", { name: "Download clip.obj, revision 1" }).getAttribute("href")).toBe(
    `${detail}/revisions/clip/original`,
  );
});
