import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { fireEvent, render, screen, waitFor } from "../../__tests__/as-member";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { setReleaseFixture } from "../../__tests__/release-fixture";
import { ProjectsApp } from "../app";
import { workshop } from "./fixtures";

const path = "/api/projects/artifacts";
const read = `GET ${path}`;
const id = "d4464fe5-f670-41c5-a3a0-becd71e938ff";
const DAY = 86_400_000;
// One clock, so that a run across midnight still expects the right day.
const now = Date.now();
const ahead = (days: number) => new Date(now + days * DAY).toISOString();
const shown = (days: number) =>
  new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" }).format(now + days * DAY);

const bracket = {
  id,
  uploaded_at: ahead(-2),
  original: { file_name: "bracket.gcode", sha256: `${"a".repeat(32)}${"b".repeat(32)}` },
  state: "unused",
  reasons: [] as string[],
  removes_at: ahead(28) as string | null,
};
const kept = (...reasons: string[]) => ({ ...bracket, state: "kept", reasons, removes_at: null });
const discarded = { ...bracket, state: "discarded", removes_at: ahead(5) };
const list = (...artifacts: unknown[]) => ({
  body: { artifacts },
  headers: { "X-Prism3D-Import-Scope": "ada" },
});

function open(reply: { status?: number; body?: unknown }, address = `/workspace/uploads/${id}`) {
  const api = fakeApi({
    [read]: reply,
    "GET /api/projects/storage/destinations": {
      body: { locations: [{ ...workshop, is_default: true, available: true }] },
    },
    [`PUT ${path}/${id}/retention`]: { body: {} },
    [`PUT ${path}/${id}/pin`]: { body: {} },
  });
  window.history.replaceState(null, "", address);
  render(<ProjectsApp />);
  const user = userEvent.setup();
  const click = async (name: string) => user.click(await screen.findByRole("button", { name }));
  return { api, user, click };
}

const heading = (name: string) => screen.findByRole("heading", { name, level: 1 });

test("each upload says how long it stays, and Back returns to the row that was opened", async () => {
  const other = {
    ...kept("pinned", "unconfirmed_print"),
    id: "two",
    original: { ...bracket.original, file_name: "b.gcode" },
  };
  const { user } = open(list(bracket, other, { ...discarded, id: "three" }), "/workspace/uploads");
  await heading("Your print uploads");
  expect(screen.getByText(`Not used yet · Removed automatically on ${shown(28)}`)).toBeTruthy();
  expect(screen.getByText("A print may have started · Kept")).toBeTruthy();
  expect(screen.getByText(`Discarded · Recoverable until ${shown(5)}`)).toBeTruthy();
  await user.click(screen.getByRole("link", { name: "b.gcode" }));
  expect(await heading("Print upload")).toBe(document.activeElement as HTMLElement);
  window.history.back();
  await heading("Your print uploads");
  await waitFor(() => expect(document.activeElement?.textContent).toBe("b.gcode"));
});

test("Workspace leads to an empty list", async () => {
  const { api, user } = open(list(), "/workspace");
  api.route("GET /api/projects/designs", { body: { scope: "ada", revision: "1", items: [] } });
  api.route("GET /api/projects/library", { body: { projects: [] } });
  await user.click(await screen.findByRole("link", { name: "Print uploads" }));
  expect(await screen.findByText("No print uploads yet.")).toBeTruthy();
  expect(document.title).toBe("Workspace · Prism3D");
  expect(await heading("Your print uploads")).toBe(document.activeElement as HTMLElement);
});

test("returning to the tab hides the old list until the profile is confirmed", async () => {
  const { api } = open(list(bracket), "/workspace/uploads");
  const row = await screen.findByRole("link", { name: "bracket.gcode" });
  const reply = Promise.withResolvers<ReturnType<typeof list>>();
  api.route(read, () => reply.promise);
  fireEvent.focus(window);
  await waitFor(() => expect(screen.queryByRole("link", { name: "bracket.gcode" })).toBeNull());
  expect(row.isConnected).toBe(true);
  reply.resolve(list());
  expect(await screen.findByText("No print uploads yet.")).toBeTruthy();
});

test("discarding asks first, can be cancelled and can be undone", async () => {
  const { api, click } = open(list(bracket));
  await click("Discard");
  expect(await heading("Discard this upload?")).toBe(document.activeElement as HTMLElement);
  expect(screen.getByText(`recover it until ${shown(7)}`, { exact: false })).toBeTruthy();
  await click("Keep upload");
  await heading("Print upload");
  expect(api.sent("PUT", `${path}/${id}/retention`)).toHaveLength(0);

  await click("Discard");
  api.route(read, list(discarded));
  await click("Discard");
  expect(await screen.findByText(`Discarded · Recoverable until ${shown(5)}`)).toBeTruthy();
  api.route(read, list({ ...bracket, removes_at: ahead(30) }));
  await click("Recover");
  expect(await screen.findByText("Recovered")).toBeTruthy();
  expect(screen.getByText(`Removed automatically on ${shown(30)}`, { exact: false })).toBeTruthy();
  const sent = api.sent("PUT", `${path}/${id}/retention`).map(({ body }) => body);
  expect(sent).toEqual([{ discarded: true }, { discarded: false }]);
});

test("a print that starts during the question blocks the discard", async () => {
  const { api, click } = open(list(bracket));
  await click("Discard");
  api.route(`PUT ${path}/${id}/retention`, () => {
    api.route(read, list(kept("print")));
    return { status: 409, body: { error: "This upload is needed for a print." } };
  });
  await click("Discard");
  expect(await screen.findByText("Can't discard while a print needs it")).toBeTruthy();
  expect(screen.getByRole("alert").textContent).toBe("This upload is needed for a print.");
  expect(screen.queryByRole("button", { name: "Discard" })).toBeNull();
});

test("a failed recovery stays recoverable", async () => {
  const { api, click } = open(list(discarded));
  api.route(`PUT ${path}/${id}/retention`, () => Promise.reject(new TypeError("offline")));
  await click("Recover");
  expect((await screen.findByRole("alert")).textContent).toBe("Couldn't confirm the change. Try again.");
  expect(screen.getByRole("button", { name: "Recover" })).toBeTruthy();
});

test("an upload that is about to go offers to pin it", async () => {
  const { api, click } = open(list({ ...bracket, removes_at: ahead(2.5) }));
  expect(await screen.findByText(/Removed automatically in 3 days/)).toBeTruthy();
  api.route(read, list(kept("pinned")));
  await click("Pin to keep");
  expect(await screen.findByText("Pinned · Won't expire")).toBeTruthy();
  await click("Unpin");
  const sent = api.sent("PUT", `${path}/${id}/pin`).map(({ body }) => body);
  expect(sent).toEqual([{ pinned: true }, { pinned: false }]);
});

test("the last day is not shown as zero days", async () => {
  open(list({ ...bracket, removes_at: ahead(-0.01) }));
  expect(await screen.findByText(/Removed automatically within a day/)).toBeTruthy();
});

test.each([
  ["unconfirmed_print", "Can't discard yet"],
  ["recorded_print", "An upload used by a recorded print can't be discarded here."],
  ["library", "It now follows that project's rules, so Discard isn't offered here."],
])("a file kept for %s explains why it can't be discarded", async (reason, text) => {
  open(list(kept(reason)));
  expect(await screen.findByText(text)).toBeTruthy();
  expect(screen.queryByRole("button", { name: /Discard|Unpin/ })).toBeNull();
});

test("someone else's upload and a removed one look the same", async () => {
  open(list());
  expect(await screen.findByRole("heading", { name: "This upload isn't available" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Back to Workspace" }).getAttribute("href")).toBe("/workspace");
});

test("standalone Projects shows the same uploads without the workshop's screens", async () => {
  setReleaseFixture(["projects", "settings"]);
  fakeApi({ [read]: list(bracket) });
  window.history.replaceState(null, "", "/workspace/uploads");
  render(<ProjectsApp standalone />);
  expect(await screen.findByRole("link", { name: "bracket.gcode" })).toBeTruthy();
  expect(document.title).toBe("Workspace · Projects");
  expect(screen.queryByRole("link", { name: "Printers" })).toBeNull();
});

test("a list that can't be read can be tried again", async () => {
  const { api, click } = open({ status: 503 });
  expect((await screen.findByRole("alert")).textContent).toBe("Couldn't load your print uploads.");
  api.route(read, { status: 401 });
  await click("Try again");
  expect(await screen.findByText("Sign in to see your print uploads.")).toBeTruthy();
});

const file = new File(["G1 X1 E1"], "clip.gcode");
const choose = async () => fireEvent.change(await screen.findByLabelText("Sliced file"), { target: { files: [file] } });

test("a lost upload is sent again as the same upload", async () => {
  const { api, click } = open(list(), "/workspace/uploads");
  api.route(`POST ${path}`, () => Promise.reject(new TypeError("offline")));
  await choose();
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("unfinished");
  const unavailable = Promise.withResolvers<{ status: number; body: unknown }>();
  api.route(`POST ${path}`, () => unavailable.promise);
  await click("Upload again");
  await screen.findByRole("status");
  expect(screen.queryByRole("button", { name: "Upload again" })).toBeNull();
  unavailable.resolve({ status: 503, body: { error: "Project storage is unavailable." } });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("unfinished");
  api.route(`POST ${path}`, { status: 201, body: {} });
  api.route(read, list(bracket));
  await click("Upload again");
  expect(await screen.findByText("Uploaded clip.gcode.")).toBeTruthy();
  expect(screen.getByRole("link", { name: "bracket.gcode" })).toBeTruthy();
  const sent = api.sent("POST", path);
  expect(sent).toHaveLength(3);
  const ids = sent.map(({ body }) => (body as FormData).get("upload_id"));
  expect(new Set(ids).size).toBe(1);
  expect((nth(sent, 0).body as FormData).get("location_id")).toBe(workshop.id);
  expect(nth(sent, 0).headers.get("X-Prism3D-Import-Scope")).toBe("ada");
});

test("a lost connection keeps the file, but never shows it to someone else", async () => {
  const { api, click } = open(list(), "/workspace/uploads");
  const offline = () => Promise.reject(new TypeError("offline"));
  await screen.findByText("No print uploads yet.");
  api.route(`POST ${path}`, offline);
  api.route(read, offline);
  await choose();
  await screen.findByText("Couldn't load your print uploads.");
  api.route(read, list());
  await click("Try again");
  api.route(`POST ${path}`, { status: 201, body: {} });
  await click("Upload again");
  expect(await screen.findByText("Uploaded clip.gcode.")).toBeTruthy();
  const ids = api.sent("POST", path).map(({ body }) => (body as FormData).get("upload_id"));
  expect(ids).toHaveLength(2);
  expect(new Set(ids).size).toBe(1);

  api.route(read, { ...list(bracket), headers: { "X-Prism3D-Import-Scope": "bob" } });
  fireEvent.focus(window);
  expect(await screen.findByRole("link", { name: "bracket.gcode" })).toBeTruthy();
  expect(screen.queryByText("clip.gcode", { exact: false })).toBeNull();
  api.route(read, list());
  fireEvent.focus(window);
  expect(await screen.findByText("No print uploads yet.")).toBeTruthy();
  expect(screen.queryByText("clip.gcode", { exact: false })).toBeNull();
});

test("a list read from before a change doesn't replace the result", async () => {
  const { api, click } = open(list(bracket));
  const saved = Promise.withResolvers<{ body: unknown }>();
  api.route(`PUT ${path}/${id}/pin`, () => saved.promise);
  await click("Pin");
  const stale = Promise.withResolvers<ReturnType<typeof list>>();
  api.route(read, () => stale.promise);
  const reads = api.sent("GET", path).length;
  fireEvent.focus(window);
  await waitFor(() => expect(api.sent("GET", path).length).toBeGreaterThan(reads));
  api.route(read, list(kept("pinned")));
  saved.resolve({ body: {} });
  await waitFor(() => expect(api.sent("GET", path).length).toBeGreaterThan(reads + 1));
  stale.resolve(list(bracket));
  expect(await screen.findByText("Pinned · Won't expire")).toBeTruthy();
});

test("a refused file can't be sent again, and no storage is explained", async () => {
  const { api, user } = open(list(), "/workspace/uploads");
  api.route(`POST ${path}`, { status: 422, body: { error: "Choose a sliced file." } });
  await choose();
  expect((await screen.findByRole("alert")).textContent).toBe("clip.gcode wasn't uploaded. Choose a sliced file.");
  expect(screen.queryByRole("button", { name: "Upload again" })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Upload a file" }));
  api.route("GET /api/projects/storage/destinations", { body: { locations: [] } });
  await choose();
  expect(await screen.findByText(/Couldn't reach the workshop's storage location/)).toBeTruthy();
});
