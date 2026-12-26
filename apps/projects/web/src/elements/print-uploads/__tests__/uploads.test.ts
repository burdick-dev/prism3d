import { afterEach, expect, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { cleanupProjectsFixture, projectsFixture } from "../../../screen/__tests__/fixture";
import { element } from "../print-uploads";

afterEach(cleanupProjectsFixture);

const path = "/api/projects/artifacts";
const listPath = "/workspace/uploads";
const read = `GET ${path}`;
const storage = "GET /api/projects/storage/destinations";
const workshop = { id: "workshop", name: "Workshop Library", kind: "bundled", is_default: true, available: true };
const id = "d4464fe5-f670-41c5-a3a0-becd71e938ff";
const pin = `${path}/${id}/pin`;
const retention = `${path}/${id}/retention`;
const day = 86_400_000;
const now = Date.now();
const ahead = (days: number) => new Date(now + days * day).toISOString();
const shown = (days: number) =>
  new Intl.DateTimeFormat(undefined, { day: "numeric", month: "short" }).format(now + days * day);
const bracket = {
  id,
  uploaded_at: ahead(-2),
  original: { file_name: "bracket.gcode", sha256: `${"a".repeat(32)}${"b".repeat(32)}` },
  state: "unused",
  reasons: [] as string[],
  removes_at: ahead(28),
};
const kept = (...reasons: string[]) => ({ ...bracket, state: "kept", reasons, removes_at: null });
const discarded = { ...bracket, state: "discarded", removes_at: ahead(5) };
const list = (...artifacts: unknown[]) => ({ body: { artifacts }, headers: { "X-Prism3D-Import-Scope": "ada" } });
const click = async (name: string) => fireEvent.click(await screen.findByRole("button", { name }));
const heading = (name: string) => screen.findByRole("heading", { name, level: 1 });
const file = new File(["G1 X1 E1"], "clip.gcode");
const choose = async () => fireEvent.change(await screen.findByLabelText("Sliced file"), { target: { files: [file] } });

function open(reply: { status?: number; body?: unknown }, address = `${listPath}/${id}`) {
  const api = projectsFixture(
    {
      [read]: reply,
      [storage]: { body: { locations: [workshop] } },
      [`PUT ${pin}`]: { body: {} },
      [`PUT ${retention}`]: { body: {} },
    },
    { path: address },
  );
  const view = api.mount("projects-print-uploads", element, { path: address });
  return { ...api, view };
}

test("each upload shows when it expires, and a return identifies the original row", async () => {
  const pinned = {
    ...kept("pinned", "unconfirmed_print"),
    id: "two",
    original: { ...bracket.original, file_name: "b.gcode" },
  };
  const { view } = open(list(bracket, pinned, { ...discarded, id: "three" }), listPath);
  await heading("Your print uploads");
  const trail = within(screen.getByRole("navigation", { name: "Breadcrumb" }));
  expect(trail.getByRole("link").getAttribute("href")).toBe("/workspace");
  expect(screen.getByText(`Not used yet · Removed automatically on ${shown(28)}`)).toBeInstanceOf(HTMLElement);
  expect(screen.getByText("A print may have started · Kept")).toBeInstanceOf(HTMLElement);
  expect(screen.getByText(`Discarded · Recoverable until ${shown(5)}`)).toBeInstanceOf(HTMLElement);
  const row = screen.getByRole("link", { name: "b.gcode" });
  expect(row.getAttribute("href")).toBe(`${listPath}/two`);
  view.arrived = true;
  view.path = `${listPath}/two`;
  expect(await heading("Print upload")).toBe(document.activeElement as HTMLElement);
  expect(trail.getByRole("link", { name: "Print uploads" }).getAttribute("href")).toBe(listPath);
  view.point = { trigger: `${listPath}/two`, top: 0, filter: "" };
  view.path = listPath;
  await heading("Your print uploads");
  expect(document.activeElement).toBe(screen.getByRole("link", { name: "b.gcode" }));
});

test("returning to the tab hides the mounted old rows until the profile is confirmed", async () => {
  const api = open(list(bracket), listPath);
  const row = await screen.findByRole("link", { name: bracket.original.file_name });
  const reply = Promise.withResolvers<ReturnType<typeof list>>();
  api.route(read, () => reply.promise);
  fireEvent.focus(window);
  await waitFor(() => expect(screen.queryByRole("link", { name: bracket.original.file_name })).toBeNull());
  expect(row.isConnected).toBe(true);
  reply.resolve(list());
  await screen.findByText("No print uploads yet.");
  expect(screen.queryByRole("link", { name: bracket.original.file_name })).toBeNull();
});

test("discarding asks first, can be cancelled and can be undone", async () => {
  const api = open(list(bracket));
  await click("Discard");
  expect(await heading("Discard this upload?")).toBe(document.activeElement as HTMLElement);
  await click("Keep upload");
  await heading("Print upload");
  expect(api.sent("PUT", retention)).toHaveLength(0);

  await click("Discard");
  api.route(read, list(discarded));
  await click("Discard");
  await screen.findByText(`Discarded · Recoverable until ${shown(5)}`);
  api.route(read, list({ ...bracket, removes_at: ahead(30) }));
  await click("Recover");
  expect((await screen.findByText("Recovered")).getAttribute("role")).toBe("status");
  expect(api.sent("PUT", retention).map(({ body }) => body)).toEqual([{ discarded: true }, { discarded: false }]);
});

test("a print starting during confirmation prevents discard and limits available actions", async () => {
  const api = open(list(bracket));
  await click("Discard");
  api.route(`PUT ${retention}`, () => {
    api.route(read, list(kept("print")));
    return { status: 409, body: { error: "This upload is needed for a print." } };
  });
  await click("Discard");
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("change_refused");
  expect((await screen.findByRole("status")).getAttribute("data-kept-reason")).toBe("print");
  expect(screen.queryByRole("button", { name: "Discard" })).toBeNull();
});

test.each([
  ["a lost reply", null],
  ["a timeout reply", 408],
  ["a server failure", 503],
] as const)("an upload can still be recovered after %s", async (_failure, status) => {
  const api = open(list(discarded));
  api.route(`PUT ${retention}`, () => (status === null ? Promise.reject(new TypeError("offline")) : { status }));
  await click("Recover");
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("change_unconfirmed");
  expect(screen.getByRole("button", { name: "Recover" }).hasAttribute("disabled")).toBe(false);
});

test("pin is kept by the authority and unpin uses the same record", async () => {
  const api = open(list({ ...bracket, removes_at: ahead(2.5) }));
  await screen.findByText(/Removed automatically in 3 days/);
  api.route(read, list(kept("pinned")));
  await click("Pin to keep");
  await click("Unpin");
  expect(api.sent("PUT", pin).map(({ body }) => body)).toEqual([{ pinned: true }, { pinned: false }]);
});

test.each(["unconfirmed_print", "recorded_print", "library"] as const)(
  "a file kept for %s explains why it can't be discarded",
  async (reason) => {
    open(list(kept(reason)));
    const row = await screen.findByRole("region", { name: bracket.original.file_name });
    const status = within(row).getByRole("status");
    expect(status.getAttribute("data-kept-reason")).toBe(reason);
    expect((status.textContent ?? "").trim().length).toBeGreaterThan(0);
    expect(screen.queryByRole("button", { name: /Discard|Unpin/ })).toBeNull();
  },
);

test("missing or another profile's upload does not reveal the filename", async () => {
  open(list());
  await screen.findByRole("heading", { name: "This upload isn't available" });
  expect(screen.getByRole("link", { name: "Back to Workspace" }).getAttribute("href")).toBe("/workspace");
  expect(screen.queryByRole("button", { name: "Recover" })).toBeNull();
});

test("a retry can distinguish signed-out access from an unavailable list", async () => {
  const api = open({ status: 503 });
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  expect(screen.getByRole("link", { name: "Print uploads" }).getAttribute("href")).toBe(listPath);
  api.route(read, { status: 401 });
  await click("Try again");
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-error")).toBe("sign_in_required"));
});

test("a lost reply retries the same upload and destination with a profile precondition", async () => {
  const api = open(list(), listPath);
  api.route(`POST ${path}`, () => Promise.reject(new TypeError("offline")));
  await choose();
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("unfinished");
  api.route(`POST ${path}`, { status: 503, body: { error: "Project storage is unavailable." } });
  await click("Upload again");
  await waitFor(() => expect(api.sent("POST", path)).toHaveLength(2));
  await screen.findByRole("button", { name: "Upload again" });
  api.route(`POST ${path}`, { status: 201 });
  api.route(read, list(bracket));
  await click("Upload again");
  await screen.findByRole("link", { name: bracket.original.file_name });
  const sent = api.sent("POST", path);
  expect(sent).toHaveLength(3);
  expect(new Set(sent.map(({ body }) => (body as FormData).get("upload_id"))).size).toBe(1);
  expect(sent.map(({ body }) => (body as FormData).get("location_id"))).toEqual(["workshop", "workshop", "workshop"]);
  expect(sent.map(({ headers }) => headers.get("X-Prism3D-Import-Scope"))).toEqual(["ada", "ada", "ada"]);
});

test("a lost connection retains the file for the same scope, never for a different profile", async () => {
  const api = open(list(), listPath);
  const offline = () => Promise.reject(new TypeError("offline"));
  await screen.findByText("No print uploads yet.");
  api.route(read, offline);
  api.route(`POST ${path}`, offline);
  await choose();
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("load_failed");
  api.route(read, list());
  await click("Try again");
  await screen.findByRole("button", { name: "Upload again" });
  api.route(read, { ...list(), headers: { "X-Prism3D-Import-Scope": "bob" } });
  fireEvent.focus(window);
  await waitFor(() => expect(api.sent("GET", path).length).toBeGreaterThan(3));
  await screen.findByText("No print uploads yet.");
  expect(screen.queryByRole("button", { name: "Upload again" })).toBeNull();
  expect(api.sent("POST", path)).toHaveLength(1);
});

test("a read started before a write cannot replace the confirmed newer status", async () => {
  const api = open(list(bracket));
  const saved = Promise.withResolvers<{ body: unknown }>();
  api.route(`PUT ${pin}`, () => saved.promise);
  await click("Pin");
  const stale = Promise.withResolvers<ReturnType<typeof list>>();
  api.route(read, () => stale.promise);
  fireEvent.focus(window);
  await waitFor(() => expect(api.sent("GET", path)).toHaveLength(2));
  api.route(read, list(kept("pinned")));
  saved.resolve({ body: {} });
  await screen.findByRole("button", { name: "Unpin" });
  stale.resolve(list(bracket));
  expect(screen.queryByRole("button", { name: "Discard" })).toBeNull();
});

test("a definitively refused file is not retryable; no destination means no upload request", async () => {
  const api = open(list(), listPath);
  api.route(`POST ${path}`, { status: 422, body: { error: "Choose a sliced file." } });
  await choose();
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("refused");
  expect(screen.queryByRole("button", { name: "Upload again" })).toBeNull();
  api.route(storage, { body: { locations: [] } });
  await choose();
  await screen.findByText(
    "Upload didn't finish. clip.gcode wasn't queued. Couldn't reach the workshop's storage location.",
  );
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("unfinished");
  expect(api.sent("POST", path)).toHaveLength(1);
});
