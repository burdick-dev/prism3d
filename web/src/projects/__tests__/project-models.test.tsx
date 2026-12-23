import { expect, test } from "bun:test";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { ProjectsApp } from "../app";
import { workshop } from "./fixtures";

const projectPath = "/api/projects/library/hinge";
const historyPath = `${projectPath}/files`;
const modelsPath = `${projectPath}/models`;
const models = [
  { id: "left", name: "Model 1" },
  { id: "right", name: "Pin" },
];
const original = { file_name: "body.3mf", size: 100, sha256: "b".repeat(64) };
const root = {
  ...original,
  id: "import",
  saved_at: "2026-04-03T13:12:11Z",
  saved_by: "maker",
  origin: "manual_import",
  parent_revision_id: null,
  derivation: null,
};
const print = { id: "body", model_id: "left", file_name: original.file_name, kind: "print", revisions: [root] };
const pin = { ...root, id: "pin1", file_name: "pin.step", origin: "local_upload" };
const next = { ...pin, id: "pin2", origin: "parent", parent_revision_id: pin.id };
const part = { id: "pin", model_id: "right", file_name: pin.file_name, kind: "exchange", revisions: [pin, next] };
const first = { ...pin, id: "layout1", file_name: "plate.3mf" };
const plate = {
  ...first,
  id: "layout2",
  origin: "parent",
  parent_revision_id: first.id,
  derivation: { revision_ids: [pin.id, root.id], tool: "Plate editor", settings: "2 copies" },
};
const layout = { id: "plate", model_id: null, file_name: first.file_name, kind: "print", revisions: [first, plate] };
const sliced = {
  ...pin,
  id: "slice",
  file_name: "plate.gcode",
  derivation: { revision_ids: [plate.id], tool: "OrcaSlicer", settings: "0.2 mm" },
};
const output = { id: "gcode", model_id: null, file_name: sliced.file_name, kind: "sliced", revisions: [sliced] };
const files = [print, part, layout, output];
const project = {
  id: "hinge",
  title: "Hinge",
  source_url: "https://models.example/hinge",
  creator: "Ada",
  license: "CC BY",
  file_name: original.file_name,
  revision_id: root.id,
  original,
  location_id: workshop.id,
  location_name: workshop.name,
  location_revision: "1",
  file_count: files.length,
};

function openProject(can_move = true, body: unknown = { models, files }) {
  const api = fakeApi({
    [`GET ${projectPath}`]: { body: { ...project, can_move } },
    [`GET ${historyPath}`]: { body },
  });
  window.history.replaceState(null, "", "/projects/library/hinge");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  return { api, user };
}

test("readers see the imported 3MF once under its model and unassigned files at project level", async () => {
  openProject(false);
  const body = within(await screen.findByRole("region", { name: "Model 1" }));
  expect(body.getByRole("link", { name: "Download original" })).toBeTruthy();
  expect(body.getByRole("link", { name: "Download 3MF" })).toBeTruthy();
  expect(screen.getAllByRole("heading", { name: original.file_name })).toHaveLength(1);
  const projectFiles = within(screen.getByRole("region", { name: "Project files" }));
  expect(projectFiles.getByRole("heading", { name: "plate.3mf" })).toBeTruthy();
  expect(projectFiles.getByRole("heading", { name: "plate.gcode" })).toBeTruthy();
  expect(screen.getByText("4 files")).toBeTruthy();
  expect(screen.queryByRole("button", { name: /New model|Rename|Record inputs/ })).toBeNull();
  expect(screen.queryByRole("combobox")).toBeNull();
});

test("a writer creates a trimmed model, then renames that empty model without changing files", async () => {
  const { user, api } = openProject();
  const added = { id: "new", name: "Stop" };
  api.route(`POST ${modelsPath}`, {
    status: 201,
    body: added,
  });
  await user.click(await screen.findByRole("button", { name: "New model" }));
  const name = screen.getByRole("textbox", { name: "Model name" });
  const create = screen.getByRole<HTMLButtonElement>("button", { name: "Create model" });
  await user.type(name, "   ");
  expect(create.disabled).toBe(true);
  await user.type(name, "Stop  ");
  api.route(`GET ${historyPath}`, { body: { files, models: [...models, added] } });
  await user.click(create);
  expect(await screen.findByRole("heading", { name: "Stop" })).toBeTruthy();
  expect(nth(api.sent("POST", modelsPath), 0).body).toEqual({ name: "Stop" });
  await user.click(screen.getByRole("button", { name: "Rename Stop" }));
  const rename = screen.getByRole<HTMLInputElement>("textbox", { name: "Model name" });
  expect(rename.value).toBe("Stop");
  await user.type(rename, " block");
  const renamed = { ...added, name: "Stop block" };
  api.route(`PUT ${modelsPath}/new`, { body: renamed });
  api.route(`GET ${historyPath}`, { body: { files, models: [...models, renamed] } });
  await user.click(screen.getByRole("button", { name: "Save name" }));
  expect(await screen.findByRole("heading", { name: "Stop block" })).toBeTruthy();
  expect(nth(api.sent("PUT", `${modelsPath}/new`), 0).body).toEqual({ name: "Stop block" });
  expect(screen.queryByRole("heading", { name: "Stop" })).toBeNull();
  expect(screen.getByText("4 files")).toBeTruthy();
});

test("long names cannot be submitted; name conflicts keep the draft editable", async () => {
  const { user, api } = openProject();
  api.route(`POST ${modelsPath}`, { status: 409, body: { error: "That model name is already in use." } });
  await user.click(await screen.findByRole("button", { name: "New model" }));
  const name = screen.getByRole<HTMLInputElement>("textbox", { name: "Model name" });
  const create = screen.getByRole<HTMLButtonElement>("button", { name: "Create model" });
  await user.click(name);
  await user.paste("a".repeat(80));
  expect(create.disabled).toBe(false);
  await user.type(name, "x");
  expect(create.disabled).toBe(true);
  await user.clear(name);
  await user.type(name, "pin");
  await user.click(create);
  expect((await screen.findByRole("alert")).textContent).toBe("That model name is already in use.");
  expect(name.value).toBe("pin");
  await user.type(name, " cap");
  expect(screen.queryByRole("alert")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("textbox", { name: "Model name" })).toBeNull();
});

test("submitting twice while a model is being created cannot send a duplicate write", async () => {
  const { user, api } = openProject();
  const pending = Promise.withResolvers<{ status: number; body: unknown }>();
  api.route(`POST ${modelsPath}`, () => pending.promise);
  await user.click(await screen.findByRole("button", { name: "New model" }));
  const field = screen.getByRole<HTMLInputElement>("textbox", { name: "Model name" });
  await user.type(field, "Spare");
  const form = screen.getByRole("form", { name: "New model" });
  act(() => {
    fireEvent.submit(form);
    fireEvent.submit(form);
  });
  const dialog = within(screen.getByRole("dialog", { name: "New model" }));
  expect((await dialog.findByRole("status")).getAttribute("data-state")).toBe("pending");
  expect(dialog.getByRole<HTMLButtonElement>("button", { name: "Cancel" }).disabled).toBe(true);
  expect(api.sent("POST", modelsPath)).toHaveLength(1);
  expect(field.disabled).toBe(true);
  pending.resolve({ status: 503, body: { error: "Not available" } });
  expect((await screen.findByRole("alert")).textContent).toBe("Not available");
  expect(field.disabled).toBe(false);
});

test("reassigning a file moves its whole history; the original can also be unassigned", async () => {
  const { user, api } = openProject();
  const destination = await screen.findByRole("region", { name: "Model 1" });
  const path = `${historyPath}/pin/model`;
  api.route(`PUT ${path}`, { body: { file_id: "pin", model_id: "left" } });
  const moved = { ...part, model_id: "left" };
  api.route(`GET ${historyPath}`, { body: { models, files: [print, moved, layout, output] } });
  await user.selectOptions(screen.getByRole("combobox", { name: "Model for pin.step" }), "Model 1");
  expect(await within(destination).findByRole("link", { name: "Download pin.step, revision 2" })).toBeTruthy();
  expect(within(destination).getByRole("link", { name: "Download pin.step, revision 1" })).toBeTruthy();
  expect(nth(api.sent("PUT", path), 0).body).toEqual({ model_id: "left" });
  const importPath = `${historyPath}/body/model`;
  api.route(`PUT ${importPath}`, { body: { file_id: print.id, model_id: null } });
  api.route(`GET ${historyPath}`, { body: { models, files: [{ ...print, model_id: null }, moved, layout, output] } });
  await user.selectOptions(screen.getByRole("combobox", { name: "Model for body.3mf" }), "Project files");
  const projectFiles = within(screen.getByRole("region", { name: "Project files" }));
  expect(await projectFiles.findByRole("link", { name: "Download original" })).toBeTruthy();
  expect(nth(api.sent("PUT", importPath), 0).body).toEqual({ model_id: null });
  expect(screen.getAllByRole("link", { name: "Download original" })).toHaveLength(1);
});

test("an interrupted assignment leaves the file in its former model with a retryable control", async () => {
  const { user, api } = openProject();
  api.route(`PUT ${historyPath}/body/model`, () => Promise.reject(new TypeError("offline")));
  const select = await screen.findByRole<HTMLSelectElement>("combobox", { name: "Model for body.3mf" });
  await user.selectOptions(select, "Pin");
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("assign_failed");
  expect(select.value).toBe("left");
  expect(select.disabled).toBe(false);
});

test("a confirmed assignment survives a failed refresh, including the updated input labels", async () => {
  const { user, api } = openProject();
  const select = await screen.findByRole("combobox", { name: "Model for body.3mf" });
  api.route(`PUT ${historyPath}/body/model`, { body: { file_id: print.id, model_id: "right" } });
  api.route(`GET ${historyPath}`, { status: 503 });
  await user.selectOptions(select, "Pin");
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("refresh_failed");
  const pin = within(screen.getByRole("region", { name: "Pin" }));
  expect(pin.getByRole("link", { name: "Download original" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Pin · body.3mf, revision 1" })).toBeTruthy();
});

test("a confirmed new model stays available as a destination if the next read fails", async () => {
  const { user, api } = openProject();
  await user.click(await screen.findByRole("button", { name: "New model" }));
  api.route(`POST ${modelsPath}`, { status: 201, body: { id: "new", name: "Spacer" } });
  api.route(`GET ${historyPath}`, { status: 503 });
  await user.type(screen.getByRole("textbox", { name: "Model name" }), "Spacer");
  await user.click(screen.getByRole("button", { name: "Create model" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("refresh_failed");
  const select = within(screen.getByRole("combobox", { name: "Model for body.3mf" }));
  expect(select.getByRole("option", { name: "Spacer" })).toBeTruthy();
});

test("a rename for the wrong model is not accepted as confirmation", async () => {
  const { user, api } = openProject();
  api.route(`PUT ${modelsPath}/left`, { body: { id: "another", name: "Body" } });
  await user.click(await screen.findByRole("button", { name: "Rename Model 1" }));
  const name = screen.getByRole<HTMLInputElement>("textbox", { name: "Model name" });
  await user.clear(name);
  await user.type(name, "Body");
  await user.click(screen.getByRole("button", { name: "Save name" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("save_failed");
  expect(name.value).toBe("Body");
  expect(screen.getByRole("heading", { name: "Model 1" })).toBeTruthy();
});

test("record actions include the import but exclude revisions already made from other files", async () => {
  openProject();
  const record = await screen.findByRole("button", { name: "Record inputs for body.3mf, revision 1" });
  expect(record).toBeTruthy();
  expect(screen.getByRole("button", { name: "Record inputs for pin.step, revision 2" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Record inputs for plate.3mf, revision 2" })).toBeNull();
});

test("two inputs saved under the same name in one model have distinguishable revision links", async () => {
  const other = { ...part, id: "pin-copy", revisions: [{ ...pin, id: "second-pin" }] };
  const inputs = { ...plate, derivation: { revision_ids: ["second-pin", "pin1"], tool: null, settings: null } };
  const revised = { ...layout, revisions: [first, inputs] };
  openProject(false, { models, files: [print, part, other, revised] });
  const revision = within(await screen.findByRole("group", { name: "plate.3mf, revision 2" }));
  const links = within(revision.getByRole("group", { name: "Made from" })).getAllByRole("link");
  expect(links.map((link) => link.textContent)).toEqual([
    "Pin · pin.step, revision 1 · second-pin",
    "Pin · pin.step, revision 1 · pin1",
  ]);
  expect(nth(links, 0).getAttribute("href")).not.toBe(nth(links, 1).getAttribute("href"));
  expect(revision.queryByText("Tool")).toBeNull();
  expect(revision.queryByText("Settings")).toBeNull();
});

test("readers trace the slice to the exact plate and its ordered inputs, not parents or latest saves", async () => {
  const { user } = openProject(false);
  const slice = within(await screen.findByRole("group", { name: "plate.gcode, revision 1" }));
  expect(slice.getByText("OrcaSlicer")).toBeTruthy();
  expect(slice.getByText("0.2 mm")).toBeTruthy();
  const inputs = within(slice.getByRole("group", { name: "Made from" }));
  const toPlate = inputs.getByRole("link", { name: /plate.3mf, revision 2/ });
  const target = screen.getByRole("group", { name: "plate.3mf, revision 2" });
  expect(toPlate.getAttribute("href")).toBe(`#${target.id}`);
  await user.click(toPlate);
  const revision = within(target);
  expect(revision.getByText("Plate editor")).toBeTruthy();
  expect(revision.getByText("2 copies")).toBeTruthy();
  expect(revision.getByText("Revision 2 · From revision 1")).toBeTruthy();
  const sources = within(revision.getByRole("group", { name: "Made from" })).getAllByRole("link");
  expect(sources.map((source) => source.textContent)).toEqual([
    "Pin · pin.step, revision 1",
    "Model 1 · body.3mf, revision 1",
  ]);
  const pinOne = screen.getByRole("group", { name: "pin.step, revision 1" });
  const imported = screen.getByRole("group", { name: "body.3mf, revision 1" });
  expect(nth(sources, 0).getAttribute("href")).toBe(`#${pinOne.id}`);
  expect(nth(sources, 1).getAttribute("href")).toBe(`#${imported.id}`);
  for (const input of [pinOne, imported]) {
    const uses = within(within(input).getByRole("group", { name: "Used in" }));
    expect(uses.getByRole("link", { name: /plate.3mf, revision 2/ }).getAttribute("href")).toBe(`#${target.id}`);
  }
  const parent = within(screen.getByRole("group", { name: "plate.3mf, revision 1" }));
  expect(parent.queryByRole("group", { name: "Used in" })).toBeNull();
});

test("older file histories offer existing revision actions, not model or input controls", async () => {
  openProject(true, { files: [print, part] });
  expect(await screen.findByRole("button", { name: "Save revision from pin.step, revision 2" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: /New model|Record inputs|Rename/ })).toBeNull();
  expect(screen.queryByRole("combobox")).toBeNull();
});
