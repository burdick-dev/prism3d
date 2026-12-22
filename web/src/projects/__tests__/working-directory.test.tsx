import { expect, test } from "bun:test";
import { screen, waitFor, within } from "@testing-library/react";
import { nth } from "../../__tests__/items";
import { detail, directory, endpoint, openProject, pending, project, ready, scan } from "./directory-fixtures";
import { archive, storagePath, workshop } from "./fixtures";

const manifest = { name: "Download project.json" };
const prepare = { name: "Prepare working directory" };
const retry = { name: "Retry update" };

async function panel() {
  return within(await screen.findByRole("region", { name: "Working directory" }));
}

test("readers can find the relative path and download the last published manifest while newer changes wait", async () => {
  openProject({ body: { ...ready, ready: false } }, false);
  const view = await panel();
  expect(view.getByRole("status").getAttribute("data-state")).toBe("pending");
  expect(view.getByText("Relative path")).toBeTruthy();
  expect(view.getByText(directory)).toBeTruthy();
  expect(view.getByText(/editable copies/i).textContent).toMatch(/review/i);
  expect(view.getByText(/editable copies/i).textContent).toMatch(/automatically.*scan/i);
  expect(view.getByText(/project\.json lists/i).textContent).toMatch(/current files/i);
  expect(view.getByText(/revision suffix/i).textContent).toMatch(/overwrite/i);
  expect(view.getByText(/history is safe/i)).toBeTruthy();
  const link = view.getByRole("link", manifest);
  expect(link.getAttribute("href")).toBe(`${detail}/project.json`);
  expect(link.hasAttribute("download")).toBe(true);
  expect(view.getAllByRole("link")).toHaveLength(1);
  expect(view.queryByRole("button")).toBeNull();
});

test("a writer can retry an unpublished directory without sending a storage path or starting another publish", async () => {
  const { user, api } = openProject({ body: pending });
  const publish = Promise.withResolvers<{ body: typeof ready }>();
  api.route(`POST ${endpoint}`, () => publish.promise);
  const view = await panel();
  expect(view.queryByRole("link")).toBeNull();
  expect(api.sent("POST", scan)).toHaveLength(0);
  api.route(`POST ${scan}`, { body: { generation: 1, location_revision: "1", changes: [] } });
  await user.click(view.getByRole("button", prepare));
  expect((await view.findByRole<HTMLButtonElement>("button", prepare)).disabled).toBe(true);
  expect(view.getByRole("status").getAttribute("data-state")).toBe("publishing");
  const request = nth(api.sent("POST", endpoint), 0);
  expect(request.headers.get("Content-Type")).toBe("application/json");
  expect(request.body).toEqual({});
  publish.resolve({ body: ready });
  expect(await view.findByRole("link", manifest)).toBeTruthy();
  expect(view.getByRole("status").getAttribute("data-state")).toBe("ready");
  expect(view.queryByRole("button")).toBeNull();
  expect(await screen.findByText("No external changes.")).toBeTruthy();
});

test("a blocked publish keeps the previous download and explains how to retry without revealing host details", async () => {
  const { user, api } = openProject({ body: { ...ready, ready: false } });
  const view = await panel();
  api.route(`POST ${endpoint}`, { status: 409, body: { error: "Conflict: /private/storage" } });
  await user.click(view.getByRole("button", retry));
  expect((await view.findByRole("alert")).getAttribute("data-error")).toBe("file_blocks");
  expect(screen.queryByText(/private\/storage/)).toBeNull();
  expect(view.getByRole("link", manifest)).toBeTruthy();
  api.route(`POST ${endpoint}`, { body: ready });
  await user.click(view.getByRole("button", retry));
  expect(await view.findByText(/up to date at last publish/i)).toBeTruthy();
  expect(view.queryByRole("alert")).toBeNull();
});

test("unavailable storage leaves history usable and a failed retry does not expose the service error", async () => {
  const { user, api } = openProject({ status: 503 });
  const view = await panel();
  expect(view.getByRole("status").getAttribute("data-state")).toBe("unavailable");
  expect(await screen.findByRole("link", { name: "Download clip.obj, revision 1" })).toBeTruthy();
  api.route(`POST ${endpoint}`, { status: 503, body: { error: "Storage: s3://private" } });
  await user.click(view.getByRole("button", prepare));
  expect((await view.findByRole("alert")).getAttribute("data-error")).toBe("unavailable");
  expect(screen.queryByText(/s3:/)).toBeNull();
  expect(view.queryByRole("link")).toBeNull();
  expect(view.getByRole<HTMLButtonElement>("button", prepare).disabled).toBe(false);
});

test.each([
  ["a host path", { ...ready, directory: "/private/storage" }],
  ["a traversal", { ...ready, directory: "Projects/../storage" }],
  ["a home path", { ...ready, directory: "~/storage" }],
  ["a Windows path", { ...ready, directory: "C:\\storage" }],
  ["a control character", { ...ready, directory: "Projects/bracket\nsecret" }],
  ["a remote URL", { ...ready, directory: "https://storage.example/folder" }],
  ["an invalid status", { ...ready, published: "false" }],
] as const)("a reply with %s cannot confirm publication", async (_, body) => {
  const { user, api } = openProject({ body: pending });
  const view = await panel();
  api.route(`POST ${endpoint}`, { body });
  await user.click(view.getByRole("button", prepare));
  expect(await view.findByRole("alert")).toBeTruthy();
  expect(view.queryByRole("link")).toBeNull();
  expect(view.getByText(directory)).toBeTruthy();
});

test("moving to a server folder replaces the bucket's status and download without a page reload", async () => {
  const { user, api } = openProject({ body: ready });
  const view = await panel();
  expect(view.getByRole("link", manifest)).toBeTruthy();
  expect(view.queryByRole("button")).toBeNull();
  api.route(`GET ${storagePath}`, { body: { locations: [workshop, archive] } });
  api.route(`POST ${detail}/move`, {
    body: { ...project, location_id: archive.id, location_name: archive.name, location_revision: "2" },
  });
  api.route(`GET ${endpoint}`, { body: { ...pending, location_id: archive.id } });
  await user.click(screen.getByRole("button", { name: "Move project" }));
  const dialog = within(screen.getByRole("dialog"));
  await user.selectOptions(await dialog.findByRole("combobox", { name: "To" }), archive.id);
  await user.click(dialog.getByRole("button", { name: "Move project" }));
  expect(await screen.findByText(archive.name)).toBeTruthy();
  const moved = await panel();
  expect(moved.getByRole("status").getAttribute("data-state")).toBe("pending");
  expect(moved.queryByRole("link")).toBeNull();
  expect(moved.getByRole("button", prepare)).toBeTruthy();
});

test.each(["GET", "POST"])(
  "a %s reporting another storage location withdraws the cached path, manifest and write action",
  async (method) => {
    const { user, api } = openProject({ body: { ...ready, ready: false } });
    const view = await panel();
    expect(view.getByRole("link", manifest)).toBeTruthy();
    api.route(`${method} ${endpoint}`, { body: { ...ready, location_id: archive.id } });
    if (method === "GET") {
      api.route(`PUT ${detail}/files/part/model`, { body: { file_id: "part", model_id: null } });
      await user.selectOptions(await screen.findByRole("combobox", { name: "Model for clip.obj" }), "Project files");
    } else {
      await user.click(view.getByRole("button", retry));
    }
    expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("location_changed");
    const changed = await panel();
    expect(changed.queryByText(directory)).toBeNull();
    expect(changed.queryByRole("link")).toBeNull();
    expect(changed.queryByRole("button")).toBeNull();
  },
);

test("recording inputs refreshes the directory even when an older service no longer supports it", async () => {
  const { api, user } = openProject({ body: ready });
  const view = await panel();
  expect(view.getByRole("link", manifest)).toBeTruthy();
  api.route(`GET ${endpoint}`, { status: 404 });
  api.route(`PUT ${detail}/revisions/import/inputs`, { body: { revision_ids: ["clip"], tool: null, settings: null } });
  await user.click(await screen.findByRole("button", { name: /Record inputs for assembly/ }));
  const dialog = within(screen.getByRole("dialog"));
  await user.click(dialog.getByRole("checkbox", { name: /clip\.obj/ }));
  await user.click(dialog.getByRole("button", { name: "Record inputs" }));
  await waitFor(() => expect(screen.queryByRole("region", { name: "Working directory" })).toBeNull());
  expect(screen.getByRole("link", { name: "Download 3MF" })).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a model rename and file save each refresh publication independently of file history", async () => {
  const { user, api } = openProject({ body: ready });
  const view = await panel();
  api.route(`GET ${endpoint}`, { body: pending });
  api.route(`PUT ${detail}/models/clamp`, { body: { id: "clamp", name: "Clamp XL" } });
  await user.click(await screen.findByRole("button", { name: "Rename Clamp" }));
  await user.type(screen.getByRole("textbox", { name: "Model name" }), " XL");
  await user.click(screen.getByRole("button", { name: "Save name" }));
  expect(await view.findByRole("button", prepare)).toBeTruthy();
  api.route(`GET ${endpoint}`, { body: ready });
  api.route(`POST ${detail}/files`, { status: 201, body: { file_id: "note", revision_id: "saved" } });
  await user.click(screen.getByRole("button", { name: "Add file" }));
  const dialog = within(screen.getByRole("dialog"));
  await user.upload(dialog.getByLabelText("Project file"), new File(["note"], "readme.txt"));
  await user.click(dialog.getByRole("button", { name: "Add file" }));
  expect(await view.findByRole("link", manifest)).toBeTruthy();
  expect(view.queryByRole("button")).toBeNull();
});
