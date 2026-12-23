import { expect, test } from "bun:test";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../__tests__/fake-api";
import { firstItems, nth } from "../../__tests__/items";
import { ProjectsApp } from "../app";
import { revisionProblem } from "../data/import-file";
import { knownSaveId, withSaveIdEntropy, workshop } from "./fixtures";

const library = "/api/projects/library";
const detail = `${library}/clip`;
const files = `${detail}/files`;
const original = { file_name: "clip.3mf", size: 2000, sha256: "a".repeat(64) };
const project = {
  id: "clip",
  title: "Cable clip",
  source_url: "https://models.example/clip",
  creator: "Ada",
  license: "CC BY",
  file_name: original.file_name,
  revision_id: "import",
  original,
  location_id: workshop.id,
  location_name: workshop.name,
  location_revision: "1",
  file_count: 2,
  can_move: true,
};
const root = {
  ...original,
  id: "import",
  origin: "manual_import",
  saved_at: "2026-04-03T13:12:11Z",
  saved_by: "1cdb183b-7d0e-486a-8ab9-8d7a0aa518da",
  parent_revision_id: null,
};
const imported = { id: "print", file_name: "clip.3mf", kind: "print", revisions: [root] };
const first = { ...root, id: "first", origin: "local_upload", file_name: "clip.step", size: 3200 };
const second = { ...first, id: "second", origin: "parent", file_name: "thin.STEP", parent_revision_id: "first" };
const third = { ...second, id: "third", file_name: "wide.step" };
const exchange = { id: "cad", file_name: first.file_name, kind: "exchange", revisions: [first, second, third] };

function openProject() {
  window.history.replaceState(null, "", "/projects/library/clip");
  const user = userEvent.setup();
  render(<ProjectsApp />);
  return user;
}

test("a large native file can be saved without a client size cutoff", () => {
  const size = 64 * 1024 * 1024;
  expect(revisionProblem({ name: "clip.gcode", size })).toBeNull();
  expect(revisionProblem({ name: "clip.gcode", size: size + 1 })).toBeNull();
  expect(revisionProblem({ name: "clip.step", size: 2 ** 32 }, "old.step")).toBeNull();
});

test("extensionless files can branch only to another extensionless name", () => {
  expect(revisionProblem({ name: "Instructions", size: 12 }, "README")).toBeNull();
  expect(revisionProblem({ name: "Instructions.txt", size: 12 }, "README")?.code).toBe("extension");
});

test("a service without file counts retains the import without requesting file history", async () => {
  const api = fakeApi({ [`GET ${detail}`]: { body: { ...project, file_count: undefined } } });
  openProject();
  expect(await screen.findByText("1 file")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Download original" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Add file" })).toBeNull();
  expect(api.sent("GET", files)).toHaveLength(0);
});

test("a writer can still move a project after loading old location-bound metadata", async () => {
  const permissions = { basis: "permission", uses: { managed_storage: "allowed" } };
  const reviewed = { ...imported, revisions: [{ ...root, permissions }] };
  fakeApi({
    [`GET ${detail}`]: { body: project },
    [`GET ${files}`]: { body: { files: [reviewed, exchange] } },
  });
  openProject();
  await screen.findByRole("button", { name: "Add file" });
  expect(screen.getByRole("button", { name: "Move project" })).toBeTruthy();
  expect(screen.queryByText(/permission/i)).toBeNull();
});

test("the initial credit note also applies to a single file's later revisions", async () => {
  fakeApi({
    [`GET ${detail}`]: { body: { ...project, file_count: 1 } },
    [`GET ${files}`]: { body: { files: [exchange] } },
  });
  openProject();
  expect(await screen.findByText(/initial save/i)).toBeTruthy();
});

test("the project credits describe only the initial save in a multi-file project", async () => {
  fakeApi({
    [`GET ${detail}`]: { body: project },
    [`GET ${files}`]: { body: { files: [imported, exchange] } },
  });
  openProject();
  expect(await screen.findByText(/initial save/i)).toBeTruthy();
  expect(screen.getByText("CC BY")).toBeTruthy();
});

test("history keeps conflicting credits on their own save and treats metadata as text", async () => {
  const attribution = {
    method: "download",
    acquired_at: "2026-04-01T10:00:00Z",
    user: { creator: "Ada", profile_author: "Jo", license: "CC BY", source_url: "https://example.org/model" },
    embedded: {
      creator: "Lee",
      profile_title: "Fast PLA",
      profile_author: null,
      license: "<img src='/tracking'>",
      license_url: "https://example.org/terms",
      source_url: "javascript:alert(1)",
    },
  };
  const permissions = { basis: "permission", uses: { managed_storage: "allowed", zip_export: "restricted" } };
  const print = { ...imported, revisions: [{ ...root, attribution, permissions }] };
  const api = fakeApi({
    [`GET ${detail}`]: { body: project },
    [`GET ${files}`]: { body: { files: [print, exchange] } },
  });
  const user = openProject();
  const initial = within(await screen.findByRole("group", { name: "clip.3mf, revision 1" }));
  await user.click(initial.getByLabelText("Attribution for clip.3mf, revision 1"));
  expect(initial.getByText("download")).toBeTruthy();
  expect(initial.getByText("2026-04-01T10:00:00Z")).toBeTruthy();
  expect(initial.getByRole("row", { name: /User.*Embedded/ })).toBeTruthy();
  expect(initial.getByRole("row", { name: "Creator Ada Lee" })).toBeTruthy();
  expect(initial.getByText(/Embedded profile: Fast PLA/)).toBeTruthy();
  expect(initial.getByRole("row", { name: "Profile author Jo Unknown" })).toBeTruthy();
  expect(initial.getByRole("row", { name: "License CC BY <img src='/tracking'>" })).toBeTruthy();
  expect(initial.getByRole("row", { name: "License URL Unknown https://example.org/terms" })).toBeTruthy();
  expect(initial.getByRole("row", { name: "Source https://example.org/model javascript:alert(1)" })).toBeTruthy();
  const credit = within(initial.getByRole("group", { name: "Credit for clip.3mf, revision 1" }));
  expect(credit.getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual([attribution.user.source_url]);
  expect(credit.getByRole("link", { name: "Open listing on example.org" })).toBeTruthy();
  expect(api.sent("GET", "/model")).toHaveLength(0);
  expect(api.sent("GET", "/terms")).toHaveLength(0);
  expect(initial.queryByText(/permission|managed storage|ZIP export|restore:/i)).toBeNull();
  const later = within(screen.getByRole("group", { name: "thin.STEP, revision 2" }));
  expect(later.getByText("Attribution unknown")).toBeTruthy();
  expect(later.queryByText(/Ada|CC BY/)).toBeNull();
});

test("a license on a later save is not a permission or a reason to fill missing credits", async () => {
  const attribution = {
    method: "local_upload",
    acquired_at: second.saved_at,
    user: { license: "CC0", source_url: "https://user@example.org" },
    embedded: { creator: "  ", source_url: "https://makerworld.com/en/models/42" },
  };
  const cad = { ...exchange, revisions: [first, { ...second, attribution }] };
  fakeApi({
    [`GET ${detail}`]: { body: project },
    [`GET ${files}`]: { body: { files: [imported, cad] } },
  });
  const user = openProject();
  const row = within(await screen.findByRole("group", { name: "thin.STEP, revision 2" }));
  await user.click(row.getByLabelText("Attribution for thin.STEP, revision 2"));
  expect(row.getByRole("row", { name: "Creator Unknown Unknown" })).toBeTruthy();
  expect(row.getByRole("row", { name: "License CC0 Unknown" })).toBeTruthy();
  const credit = within(row.getByRole("group", { name: "Credit for thin.STEP, revision 2" }));
  expect(credit.getByText(attribution.embedded.source_url)).toBeTruthy();
  expect(credit.queryAllByRole("link")).toHaveLength(0);
  expect(row.queryByText(/permission/i)).toBeNull();
});

test("read-only history shows both branches with their actual parent and exact downloads, not write actions", async () => {
  fakeApi({
    [`GET ${detail}`]: { body: { ...project, can_move: false } },
    [`GET ${files}`]: { body: { files: [imported, exchange] } },
    [`GET ${library}`]: { body: { storage_configured: true, projects: [project] } },
  });
  const user = openProject();
  const history = within(await screen.findByRole("region", { name: "Files" }));
  expect(await history.findByText("Revision 3 · From revision 1")).toBeTruthy();
  expect(history.getByText("Revision 2 · From revision 1")).toBeTruthy();
  expect(history.getByText("2 files")).toBeTruthy();
  expect(history.getByText(/clip\.3mf/)).toBeTruthy();
  expect(history.getByRole("link", { name: "Download original" }).getAttribute("href")).toBe(
    `${detail}/revisions/import/original`,
  );
  expect(history.getByRole("link", { name: "Download 3MF" }).getAttribute("href")).toBe(
    `${detail}/revisions/import/download`,
  );
  expect(history.getByText("clip.step")).toBeTruthy();
  expect(history.getByText("thin.STEP")).toBeTruthy();
  await user.click(history.getByLabelText("Details for thin.STEP, revision 2"));
  const details = within(history.getByRole("group", { name: "Revision details for thin.STEP, revision 2" }));
  expect(details.getByText("Revision ID: second")).toBeTruthy();
  expect(details.getByText("File ID: cad")).toBeTruthy();
  expect(details.getByText(`SHA-256: ${second.sha256}`)).toBeTruthy();
  expect(history.getByText("wide.step")).toBeTruthy();
  expect(history.getAllByText(/Exchange · 3.2 kB/)).toHaveLength(3);
  expect(nth(history.getAllByRole("time"), 0).getAttribute("datetime")).toBe(root.saved_at);
  for (const [name, id] of [
    ["clip.step, revision 1", "first"],
    ["thin.STEP, revision 2", "second"],
    ["wide.step, revision 3", "third"],
  ]) {
    const download = history.getByRole("link", { name: `Download ${name}` });
    expect(download.getAttribute("href")).toBe(`${detail}/revisions/${id}/original`);
    expect(download.hasAttribute("download")).toBe(true);
  }
  expect(history.queryByRole("button", { name: /Save revision|Add file/ })).toBeNull();
  await user.click(screen.getByRole("link", { name: "Back to Library" }));
  expect(await screen.findByText("2 files")).toBeTruthy();
});

test("history failures keep legacy imports downloadable, with a retry for the remaining files", async () => {
  const api = fakeApi({
    [`GET ${detail}`]: { body: { ...project, original: undefined } },
    [`GET ${files}`]: { status: 503 },
  });
  const user = openProject();
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  expect(screen.getByRole("link", { name: "Download 3MF" })).toBeTruthy();
  api.route(`GET ${files}`, {
    body: { files: [{ ...imported, revisions: [{ ...root, sha256: null, size: null }] }, exchange] },
  });
  await user.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByText("wide.step")).toBeTruthy();
  expect(screen.queryByRole("link", { name: /Download original|Download clip.3mf/ })).toBeNull();
});

function editableProject() {
  const api = fakeApi({
    [`GET ${detail}`]: { body: project },
    [`GET ${files}`]: { body: { files: [imported, exchange] } },
  });
  return { api, user: openProject() };
}

test("adding an arbitrary file saves once without a parent and refreshes the project and history", async () => {
  const { api, user } = editableProject();
  const pending = Promise.withResolvers<{ status: number; body: unknown }>();
  api.route(`POST ${files}`, () => pending.promise);
  await user.click(await screen.findByRole("button", { name: "Add file" }));
  const dialog = within(screen.getByRole("dialog", { name: "Add file" }));
  const add = dialog.getByRole<HTMLButtonElement>("button", { name: "Add file" });
  expect(add.disabled).toBe(true);
  const input = dialog.getByLabelText<HTMLInputElement>("Project file");
  await user.upload(input, new File(["instructions"], "README"));
  expect(add.disabled).toBe(false);
  const form = dialog.getByRole("form", { name: "Add file" });
  await act(async () => {
    await withSaveIdEntropy(() => {
      fireEvent.submit(form);
      fireEvent.submit(form);
    });
  });
  expect((await dialog.findByRole("status")).getAttribute("data-state")).toBe("pending");
  expect(dialog.getByRole<HTMLButtonElement>("button", { name: "Cancel" }).disabled).toBe(true);
  expect(input.disabled).toBe(true);
  const requests = api.sent("POST", files);
  expect(requests).toHaveLength(1);
  expect(nth(requests, 0).headers.get("X-Prism3D-Upload")).toBe("1");
  expect(nth(requests, 0).headers.has("Content-Type")).toBe(false);
  const body = nth(requests, 0).body;
  if (!(body instanceof FormData)) throw new Error("Expected a multipart file save.");
  expect(body.has("parent_revision_id")).toBe(false);
  expect(body.get("save_id")).toBe(knownSaveId);
  const uploaded = body.get("file");
  if (!(uploaded instanceof File)) throw new Error("Expected a saved file.");
  expect(await uploaded.text()).toBe("instructions");
  const notes = {
    id: "notes",
    file_name: "README",
    kind: "other",
    revisions: [{ ...first, id: "new", file_name: "README" }],
  };
  api.route(`GET ${files}`, { body: { files: [imported, exchange, notes] } });
  api.route(`GET ${detail}`, { body: { ...project, file_count: 3, title: "Updated clip" } });
  pending.resolve({ status: 201, body: { file_id: "notes", revision_id: "new" } });
  expect(await screen.findByRole("link", { name: "Download README, revision 1" })).toBeTruthy();
  expect(await screen.findByRole("heading", { name: "Updated clip" })).toBeTruthy();
  expect(screen.getByText("3 files")).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
});

test.each([
  ["clip.3mf, revision 1", imported, "import", "edited.3MF", 2, 1],
  ["clip.step, revision 1", exchange, "first", "short.STEP", 4, 1],
  ["thin.STEP, revision 2", exchange, "second", "long.step", 4, 2],
] as const)(
  "saving from %s retries an interrupted upload with the chosen parent and same save ID",
  async (label, base, parent, name, number, parentNumber) => {
    const { api, user } = editableProject();
    api.route(`POST ${files}`, () => Promise.reject(new TypeError("offline")));
    await user.click(await screen.findByRole("button", { name: `Save revision from ${label}` }));
    const dialog = within(screen.getByRole("dialog", { name: "Save revision" }));
    expect(dialog.getByText(label, { exact: false })).toBeTruthy();
    await user.upload(dialog.getByLabelText("Project file"), new File(["edited"], name));
    await user.click(dialog.getByRole("button", { name: "Save revision" }));
    expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("failed");
    const child = { ...second, id: "child", parent_revision_id: parent, file_name: name };
    const updated = { ...base, revisions: [...base.revisions, child] };
    api.route(`GET ${files}`, { body: { files: base === imported ? [updated, exchange] : [imported, updated] } });
    api.route(`POST ${files}`, { body: { file_id: base.id, revision_id: child.id } });
    await user.click(dialog.getByRole("button", { name: "Retry save" }));
    expect(await screen.findByRole("link", { name: `Download ${name}, revision ${number}` })).toBeTruthy();
    const ancestry = `Revision ${number} · From revision ${parentNumber}`;
    expect(screen.getAllByText(ancestry)).toHaveLength(base === imported ? 2 : 1);
    expect(screen.getByRole("link", { name: "Download original" })).toBeTruthy();
    expect(screen.getByRole("link", { name: "Download wide.step, revision 3" })).toBeTruthy();
    const [attempt, retry] = firstItems(
      api.sent("POST", files).map(({ body }) => body as FormData),
      2,
    );
    expect(attempt.get("parent_revision_id")).toBe(parent);
    expect(retry.get("parent_revision_id")).toBe(parent);
    expect(attempt.get("save_id")).toBeTruthy();
    expect(retry.get("save_id")).toBe(attempt.get("save_id"));
    expect((retry.get("file") as File).name).toBe(name);
  },
);

test("invalid revisions cannot be saved; changing a rejected file starts a new attempt", async () => {
  const { api, user } = editableProject();
  api.route(`POST ${files}`, { status: 422, body: { error: "Upload rejected." } });
  await user.click(await screen.findByRole("button", { name: "Save revision from clip.step, revision 1" }));
  const dialog = within(screen.getByRole("dialog"));
  const input = dialog.getByLabelText("Project file");
  const save = dialog.getByRole<HTMLButtonElement>("button", { name: "Save revision" });
  await user.upload(input, new File([], "empty.step"));
  expect(dialog.getByRole("alert").getAttribute("data-error")).toBe("empty");
  expect(save.disabled).toBe(true);
  await user.upload(input, new File(["wrong"], "wrong.stl"));
  expect(dialog.getByRole("alert").getAttribute("data-error")).toBe("extension");
  expect(save.disabled).toBe(true);
  await user.upload(input, new File(["one"], "one.step"));
  await user.click(save);
  expect((await dialog.findByRole("alert")).textContent).toBe("Upload rejected.");
  await user.upload(input, new File(["two"], "two.step"));
  expect(dialog.queryByRole("alert")).toBeNull();
  await user.click(dialog.getByRole("button", { name: "Save revision" }));
  await dialog.findByRole("alert");
  const [one, two] = firstItems(
    api.sent("POST", files).map(({ body }) => body as FormData),
    2,
  );
  expect(two.get("save_id")).not.toBe(one.get("save_id"));
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
});

test.each([
  { status: 202, body: { file_id: "cad", revision_id: "new" } },
  { status: 200, body: { file_id: "cad" } },
  { status: 502 },
])("an unconfirmed $status response leaves the upload retryable", async (reply) => {
  const { api, user } = editableProject();
  api.route(`POST ${files}`, reply);
  await user.click(await screen.findByRole("button", { name: "Add file" }));
  const dialog = within(screen.getByRole("dialog"));
  await user.upload(dialog.getByLabelText("Project file"), new File(["design"], "clip.FCStd"));
  await user.click(dialog.getByRole("button", { name: "Add file" }));
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("failed");
  expect(dialog.getByRole("button", { name: "Retry save" })).toBeTruthy();
});
