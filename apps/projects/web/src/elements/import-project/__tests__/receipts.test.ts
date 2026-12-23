import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import {
  archive,
  choose,
  file,
  grouped,
  headers,
  knownSaveId,
  library,
  listing,
  multipart,
  plan,
  project,
  receiptEntry,
  selectValue,
  value,
  withSaveIdEntropy,
} from "../../../intake/__tests__/fixtures";
import { cleanupProjectsFixture, member } from "../../../screen/__tests__/fixture";
import { open } from "./fixture";

afterEach(cleanupProjectsFixture);

async function review() {
  await screen.findByLabelText("Choose files");
  choose("Choose files", file("clip.step"));
  await screen.findByRole("combobox", { name: "Save to" });
  selectValue("Save to", archive.id);
  await waitFor(() => expect(screen.getByRole<HTMLOptionElement>("option", { name: "Archive" }).selected).toBe(true));
}

test("a malformed receipt and unscoped miss allow checking only; a scoped miss enables the identical explicit retry", async () => {
  const api = open({ [`POST ${grouped}`]: { status: 201, body: { project_id: "wrong", entries: [] } } });
  await review();
  fireEvent.click(screen.getByRole("button", { name: "Save to Library" }));
  await screen.findByRole("button", { name: "Check receipt" });
  const [initial] = api.sent("POST", grouped);
  const { import_id, entries } = plan(initial);
  const receipt = `${library}/receipts/${import_id}`;
  expect(screen.getByLabelText("Project name").closest("fieldset")?.disabled).toBe(true);
  expect(screen.queryByRole("button", { name: "Retry import" })).toBeNull();
  api.route(`GET ${receipt}`, { status: 404, headers });
  api.route(`POST ${grouped}`, {
    status: 200,
    body: {
      project_id: "saved",
      entries: entries.map(({ id }) => receiptEntry(id)),
    },
  });
  fireEvent.click(screen.getByRole("button", { name: "Check receipt" }));
  fireEvent.click(await screen.findByRole("button", { name: "Retry import" }));
  await waitFor(() => expect(window.location.pathname).toBe("/library/saved"));
  const [, retry] = api.sent("POST", grouped);
  expect(multipart(retry).get("plan")).toBe(multipart(initial).get("plan"));
  expect([...multipart(retry).keys()]).toEqual([...multipart(initial).keys()]);
});

test("a receipt hit opens the committed project without replaying bytes", async () => {
  const api = open();
  api.route(`POST ${grouped}`, (request) => {
    const { import_id, entries } = plan(request);
    api.route(`GET ${library}/receipts/${import_id}`, {
      body: { project_id: "recovered", entries: entries.map(({ id }) => receiptEntry(id)) },
    });
    return { status: 503 };
  });
  await review();
  fireEvent.click(screen.getByRole("button", { name: "Save to Library" }));
  await waitFor(() => expect(window.location.pathname).toBe("/library/recovered"));
  expect(api.sent("POST", grouped)).toHaveLength(1);
});

test("the manual form retries the exact listing request only after the original profile's confirmed miss", async () => {
  const api = open({ [`POST ${library}`]: { status: 503 } }, "/library/import?source=listing");
  await screen.findByLabelText("3MF file");
  choose("3MF file", file(project.file_name, "local package"));
  value("Original listing URL", listing.url);
  value("Creator (optional)", "Invented author");
  const save = await screen.findByRole<HTMLButtonElement>("button", { name: "Save project" });
  await waitFor(() => expect(save.disabled).toBe(false));
  withSaveIdEntropy(() => {
    fireEvent.submit(screen.getByRole("form", { name: "Import 3MF" }));
  });
  const retry = await screen.findByRole("button", { name: "Retry import" });
  const [initial] = api.sent("POST", library);
  const uploaded = multipart(initial).get("file");
  if (!(uploaded instanceof File)) throw new Error("Expected a multipart original");
  expect(await uploaded.text()).toBe("local package");
  expect(Object.fromEntries(multipart(initial))).toMatchObject({
    import_id: knownSaveId,
    source_url: listing.url,
    creator: "Invented author",
  });
  const receipt = `${library}/receipts/${knownSaveId}`;
  api.route(`GET ${receipt}`, { status: 404, headers: { "X-Prism3D-Import-Scope": "someone-else" } });
  fireEvent.click(retry);
  await screen.findByRole("alert");
  expect(api.sent("POST", library)).toHaveLength(1);
  api.route(`GET ${receipt}`, { status: 404, headers });
  api.route(`POST ${library}`, { status: 200, body: { ...project, source_url: listing.url } });
  fireEvent.click(await screen.findByRole("button", { name: "Retry import" }));
  await waitFor(() => expect(window.location.pathname).toBe("/library/bracket"));
  const [, resent] = api.sent("POST", library);
  expect(Object.fromEntries(multipart(resent))).toEqual(Object.fromEntries(multipart(initial)));
});

test("a replacement profile cannot see or complete the previous profile's pending review", async () => {
  const late = Promise.withResolvers<{ status: number; body: unknown }>();
  const api = open({ [`POST ${grouped}`]: () => late.promise });
  await review();
  fireEvent.click(screen.getByRole("button", { name: "Save to Library" }));
  await screen.findByRole("status");
  const [request] = api.sent("POST", grouped);
  const { entries } = plan(request);
  api.runtime.setSession({
    ...member,
    epoch: 2,
    access: { role: "member", version: 1, profile: "new", printer_ids: null },
  });
  await screen.findByRole("heading", { name: "Add to Library" });
  late.resolve({
    status: 201,
    body: { project_id: "old-member-project", entries: entries.map(({ id }) => receiptEntry(id)) },
  });
  expect(screen.queryByRole("form", { name: "Review import" })).toBeNull();
  expect(window.location.pathname).toBe("/library/import");
});
