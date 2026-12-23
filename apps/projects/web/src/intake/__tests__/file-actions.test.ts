import { afterEach, expect, test } from "bun:test";
import { createHash } from "node:crypto";
import type { BrowserRuntime } from "@prism3d/shared/runtime";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { html, LitElement } from "lit";
import { cleanupProjectsFixture } from "../../screen/__tests__/fixture";
import { FileActions } from "../file-actions";
import { saveFile } from "../file-save";
import {
  alternate,
  choose,
  file,
  files,
  fixture,
  history,
  knownSaveId,
  listing,
  multipart,
  original,
  project,
  receiptEntry,
  savedRevision,
  selectValue,
  value,
  withSaveIdEntropy,
} from "./fixtures";

afterEach(cleanupProjectsFixture);

class FileControls extends LitElement {
  private readonly files = new FileActions(this);
  runtime?: BrowserRuntime;

  protected override createRenderRoot() {
    return this;
  }
  protected override willUpdate() {
    this.files.use(this.runtime, project.id);
  }
  protected override render() {
    return html`${this.files.action(project)}${this.files.action(project, { revision: original, number: 1 })}
      ${this.files.forkAction(project, { revision: alternate, number: 2 })}${this.files.render()}`;
  }
}

async function show(trigger: string, overrides?: Parameters<typeof fixture>[0]) {
  const api = fixture(overrides, "/library/bracket");
  api.mount("test-project-file-controls", FileControls);
  fireEvent.click(await screen.findByRole("button", { name: trigger }));
  const modal = await screen.findByRole<HTMLDialogElement>("dialog");
  return { api, modal, dialog: within(modal) };
}

test("file save distinguishes a definite refusal from a dropped connection so the caller can preserve its exact attempt", async () => {
  const api = fixture();
  const draft = {
    id: project.id,
    saveId: "fixed-id",
    file: file("clip.stl"),
    listing: "",
    parentId: undefined,
    modelId: "",
    derivation: undefined,
  };
  api.route(`POST ${files}`, { status: 422, body: { error: "Incorrect file type" } });
  expect(await saveFile(api.runtime, draft, false)).toMatchObject({
    status: "rejected",
    problem: { code: "rejected" },
  });
  api.route(`POST ${files}`, () => Promise.reject(new TypeError("connection lost")));
  expect(await saveFile(api.runtime, draft, false)).toMatchObject({
    status: "uncertain",
    problem: { code: "uncertain" },
  });
  api.route(`POST ${files}`, { status: 201, body: { file_id: "part", revision_id: "new" } });
  expect(await saveFile(api.runtime, draft, true)).toEqual({ status: "saved" });
  expect(api.sent("POST", files).map((request) => multipart(request).get("save_id"))).toEqual([
    "fixed-id",
    "fixed-id",
    "fixed-id",
  ]);
});

test("Save revision does not silently switch the chosen older parent to the matching download's revision", async () => {
  const { api, dialog, modal } = await show("Save revision from clip.3mf, revision 1", {
    [`POST ${files}`]: { status: 201, body: { file_id: "plate", revision_id: "new" } },
  });
  const listingField = dialog.getByLabelText<HTMLInputElement>("Listing URL (optional)");
  expect(listingField.value).toBe("");
  choose("Project file", file("renamed.3mf"));
  const alternateListing = alternate.attribution?.user.source_url ?? "";
  value("Listing URL (optional)", alternateListing);
  const matches = await dialog.findByRole("group", { name: "Matching saves" });
  expect(within(matches).getByRole("list").children).toHaveLength(1);
  const submit = dialog.getByRole<HTMLButtonElement>("button", { name: "Save revision" });
  await waitFor(() => expect(submit.disabled).toBe(false));
  fireEvent.submit(dialog.getByRole("form", { name: "Save revision" }));
  await waitFor(() => expect(api.sent("POST", files)).toHaveLength(1));
  const form = multipart(api.sent("POST", files)[0]);
  expect(form.get("parent_revision_id")).toBe(original.id);
  expect(form.get("source_url")).toBe(alternateListing);
  expect(form.has("model_id")).toBe(false);
  await waitFor(() => expect(modal.isConnected).toBe(false));
});

test("a new download clears the previous listing and preserves explicit model and exact input choices", async () => {
  const { api, dialog, modal } = await show("Add file", {
    [`POST ${files}`]: { status: 201, body: { file_id: "added", revision_id: "new" } },
  });
  await dialog.findByRole("combobox", { name: "Model" });
  selectValue("Model", "clamp");
  choose("Project file", file("clip.3mf"));
  value("Listing URL (optional)", listing.url);
  await dialog.findByRole("group", { name: "Matching saves" });
  choose("Project file", file("updated.3mf"));
  await waitFor(() => expect(dialog.getByLabelText<HTMLInputElement>("Listing URL (optional)").value).toBe(""));
  fireEvent.click(dialog.getByRole("checkbox", { name: "Bracket · clip.stl, revision 1" }));
  await dialog.findByLabelText("Tool");
  value("Tool", "Editor");
  fireEvent.submit(dialog.getByRole("form", { name: "Add file" }));
  await waitFor(() => expect(api.sent("POST", files)).toHaveLength(1));
  const form = multipart(api.sent("POST", files)[0]);
  expect(form.get("model_id")).toBe("clamp");
  expect(form.has("parent_revision_id")).toBe(false);
  expect(form.has("source_url")).toBe(false);
  expect(JSON.parse(String(form.get("derivation")))).toEqual({
    revision_ids: ["mesh"],
    tool: "Editor",
    settings: null,
  });
  await waitFor(() => expect(modal.isConnected).toBe(false));
});

test("a renamed file with no listing matches retained original bytes locally, without choosing a revision", async () => {
  const content = "original";
  const saved = { ...original, size: content.length, sha256: createHash("sha256").update(content).digest("hex") };
  const { api, dialog } = await show("Add file", {
    [`GET ${files}`]: {
      body: {
        ...history,
        files: history.files.map((file) => ({
          ...file,
          revisions: file.revisions.map((revision) => (revision.id === saved.id ? saved : revision)),
        })),
      },
    },
    [`POST ${files}`]: { status: 201, body: { file_id: "added", revision_id: "new" } },
  });
  choose("Project file", file("unrelated-name.3mf", content));
  const matches = await dialog.findByRole("group", { name: "Matching saves" });
  expect(within(matches).getAllByRole("listitem")).toHaveLength(1);
  expect(api.sent("POST", files)).toEqual([]);
  fireEvent.submit(dialog.getByRole("form", { name: "Add file" }));
  await waitFor(() => expect(multipart(api.sent("POST", files)[0]).has("parent_revision_id")).toBe(false));
});

test("a rejected replay still keeps the original upload ID, file and listing pinned", async () => {
  const { api, dialog, modal } = await show("Add file", { [`POST ${files}`]: { status: 503 } });
  choose("Project file", file("new.3mf"));
  value("Listing URL (optional)", listing.url);
  const form = dialog.getByRole("form", { name: "Add file" });
  withSaveIdEntropy(() => {
    fireEvent.submit(form);
    fireEvent.submit(form);
  });
  await dialog.findByRole("alert");
  const replay = Promise.withResolvers<{ status: number; body: unknown }>();
  api.route(`POST ${files}`, () => replay.promise);
  fireEvent.submit(form);
  await dialog.findByRole("status");
  replay.resolve({ status: 422, body: { error: "Old service rejected the replay" } });
  await waitFor(() => expect(dialog.getByRole("alert").getAttribute("data-error")).toBe("uncertain"));
  expect(dialog.getByLabelText<HTMLInputElement>("Project file").disabled).toBe(true);
  api.route(`POST ${files}`, { status: 200, body: { file_id: "added", revision_id: "new" } });
  fireEvent.submit(form);
  await waitFor(() => expect(modal.isConnected).toBe(false));
  const bodies = api.sent("POST", files).map(multipart);
  expect(bodies).toHaveLength(3);
  expect(bodies.map((body) => body.get("save_id"))).toEqual([knownSaveId, knownSaveId, knownSaveId]);
  expect(bodies.every((body) => !body.has("parent_revision_id"))).toBe(true);
  const [first] = bodies;
  const uploaded = first?.get("file");
  if (!(uploaded instanceof File)) throw new Error("Expected a multipart original");
  expect(await uploaded.text()).toBe("mesh");
  expect(bodies.map((body) => body.get("source_url"))).toEqual([listing.url, listing.url, listing.url]);
});

test("a detail fork copies the exact revision with no browser file and leaves the source alone", async () => {
  const { api, dialog } = await show("Start from clip.3mf, revision 2", {
    [`POST ${savedRevision}`]: ({ body }) => {
      if (!body || typeof body !== "object" || !("import_id" in body) || typeof body.import_id !== "string")
        return { status: 422 };
      return {
        status: 201,
        body: { project_id: "fork", entries: [{ ...receiptEntry(body.import_id), model_id: "initial" }] },
      };
    },
  });
  await dialog.findByRole("combobox", { name: "Save to" });
  expect(dialog.queryByRole("combobox", { name: "Source project" })).toBeNull();
  value("Project name", "Variant");
  await waitFor(() =>
    expect(dialog.getByRole<HTMLButtonElement>("button", { name: "Save to Library" }).disabled).toBe(false),
  );
  fireEvent.click(dialog.getByRole("button", { name: "Save to Library" }));
  await waitFor(() => expect(window.location.pathname).toBe("/library/fork"));
  expect(api.sent("POST", savedRevision)[0]?.body).toEqual({
    import_id: expect.any(String),
    location_id: "workshop",
    source: { project_id: "bracket", revision_id: "alternate", location_revision: "binding", generation: 3 },
    destination: { type: "new", title: "Variant" },
  });
  expect(api.sent("POST", files)).toEqual([]);
});
