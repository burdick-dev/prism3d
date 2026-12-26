import { afterEach, expect, spyOn, test } from "bun:test";
import { fireEvent, screen, waitFor, within } from "@testing-library/dom";
import { releaseFetch } from "../../src/release/transport";
import { mountWorkshopRelease } from "../../src/workshop-release";
import { fakeApi } from "./fake-api";
import { inComposition } from "./release-document";
import { releaseFixture } from "./release-fixture";

const permissions = "GET /api/session/permissions";
const admin = { role: "admin", profile: "ada", version: 0 };
const member = { role: "member", profile: "grace", version: 1, printer_ids: null };
const guest = { role: "guest" };
const fleet = { "GET /api/printers": { body: [] }, "GET /api/printer-models": { body: [] } };
const settings = {
  "GET /api/sign-in-policy": { body: { required: false } },
  "GET /api/sign-in": { body: { passkeys: true, providers: [], setup: false } },
  "GET /api/identity-providers": { body: [] },
  "GET /api/settings/home-assistant": { body: { url: null, token_saved: false } },
};
let close: (() => void) | undefined;

afterEach(() => {
  close?.();
  close = undefined;
  document.body.replaceChildren();
});

async function open(path = "/") {
  window.history.replaceState(null, "", path);
  const root = document.createElement("div");
  document.body.append(root);
  close = await mountWorkshopRelease(root, location.pathname);
}

async function accessRetry() {
  const notice = await screen.findByRole("main", { name: "Workshop access" });
  return within(notice).getByRole("button", { name: "Retry" });
}

test("Workshop opens the owner fleet with the correct navigation selected", async () => {
  const api = fakeApi({ ...fleet, [permissions]: { body: admin } });
  await open();
  await screen.findByRole("heading", { name: "No printers yet" });
  expect(document.getElementsByTagName("main")).toHaveLength(1);
  expect(api.sent("GET", "/api/printers")[0]?.headers.get("X-Filament-If-Profile")).toBe("ada");
  expect(screen.getByRole("link", { name: "Printers" }).getAttribute("aria-current")).toBe("page");
  expect(screen.getByRole("link", { name: "Settings" }).getAttribute("aria-current")).toBeNull();
  expect(screen.getByRole("link", { name: "Timelapses" }).getAttribute("href")).toBe("/timelapses");
});

test("an open workshop offers read-only monitoring and not private routes", async () => {
  fakeApi({ ...fleet, [permissions]: { body: guest } });
  await open();
  await screen.findByRole("link", { name: "Sign in" });
  for (const name of ["Printers", "Filament"]) expect(screen.getAllByRole("link", { name })).toHaveLength(1);
  for (const name of ["Workspace", "Settings", "Library", "Production"])
    expect(screen.queryByRole("link", { name })).toBeNull();
});

test("a verified admin can open a single printer's calibration", async () => {
  fakeApi({
    [permissions]: { body: admin },
    "GET /api/printers/one/plate-check": {
      body: { name: "Atlas", revision: "a", area: null, references: [], trigger: null, pre_print_enabled: false },
    },
  });
  await open("/plate-check/one");
  await screen.findByRole("heading", { name: "Plate check" });
  await screen.findByRole("button", { name: "Take new photo" });
});

test("an admin opens the timelapse gallery without reading the fleet", async () => {
  const api = fakeApi({
    [permissions]: { body: admin },
    "GET /api/printers/timelapses": { body: { printers: [], clips: [] } },
  });
  await open("/timelapses");
  await screen.findByRole("heading", { name: "No timelapses yet" });
  expect(screen.getByRole("link", { name: "Capture settings" }).getAttribute("href")).toBe("/timelapses?view=settings");
  expect(api.sent("GET", "/api/printers")).toEqual([]);
});

test("a member cannot open recordings or capture settings by direct link", async () => {
  fakeApi({ ...fleet, [permissions]: { body: member } });
  await open("/timelapses?view=settings");
  await screen.findByRole("heading", { name: "Printers" });
  expect(screen.queryByRole("link", { name: "Timelapses" })).toBeNull();
  expect(screen.queryByRole("heading", { name: "Capture settings" })).toBeNull();
});

test.each([
  ["/help", guest],
  ["/help/filament/places#holders", member],
] as const)("Workshop opens %s without loading the fleet", async (path, access) => {
  const api = fakeApi({ [permissions]: { body: access } });
  await open(path);
  const help =
    path === "/help"
      ? await screen.findByRole("heading", { level: 1, name: "Help" })
      : await screen.findByRole("searchbox", { name: "Search for another page" });
  expect(help.closest("help-page")).not.toBeNull();
  expect(screen.getByRole("link", { name: "Help" }).getAttribute("aria-current")).toBe("page");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(api.sent("GET", "/api/printers")).toEqual([]);
});

test("Production places the built publication in the frame without reading Production or Printers", async () => {
  const api = fakeApi({ [permissions]: { body: admin } });
  await open("/production");
  const heading = await screen.findByRole("heading", { name: "Production" });
  expect(heading.closest("production-page") !== null).toBe(true);
  expect(screen.getByRole("link", { name: "Production" }).getAttribute("aria-current")).toBe("page");
  expect(screen.queryByRole("status")).toBeNull();
  expect(api.sent("GET", "/api/production/queue")).toEqual([]);
  expect(api.sent("GET", "/api/printers")).toEqual([]);
});

test.each([
  ["/", "printers"],
  ["/help", "help"],
  ["/production", "production"],
])("a missing publication at %s never falls back to the fleet", async (path, omitted) => {
  const api = fakeApi({ [permissions]: { body: admin } });
  const installed = ["printers", "projects", "production"].filter((owner) => owner !== omitted);
  await inComposition(releaseFixture(installed), async () => {
    await open(path);
    expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("publication_unavailable");
    expect(screen.queryByRole("status")).toBeNull();
    expect(api.sent("GET", "/api/printers")).toEqual([]);
  });
});

test.each([
  { installed: ["settings", "projects"], path: "/api/projects/storage/admin" },
  { installed: ["settings", "printers"], path: "/api/storage/admin" },
])("Storage uses $path with the verified profile, independent of Library settings", async ({ installed, path }) => {
  const api = fakeApi({
    ...settings,
    [permissions]: { body: admin },
    [`GET ${path}`]: { body: { roots: [], can_add_s3: false, locations: [], policies: [] } },
  });
  await inComposition(releaseFixture(installed), async () => {
    await open("/settings?category=storage");
    await screen.findByRole("button", { name: "Check all" });
    expect(screen.getByRole("link", { name: "Storage", current: "page" })).toBeTruthy();
    expect(api.sent("GET", path)[0]?.headers.get("X-Filament-If-Profile")).toBe("ada");
    expect(api.sent("GET", "/api/projects/storage/settings")).toEqual([]);
  });
});

test("a Settings refusal returns to the exact bookmark only if the Host confirms the session expired", async () => {
  const path = "/api/filament/api-clients";
  const api = fakeApi({ ...settings, [permissions]: { body: admin }, [`POST ${path}`]: { status: 401 } });
  await open("/settings?category=filament#invoice-reading");
  const link = await screen.findByRole("link", { name: "Settings" });
  await screen.findByRole("navigation", { name: "Settings categories" });
  expect(link.getAttribute("aria-current")).toBe("page");
  const reads = api.sent("GET", "/api/session/permissions").length;
  expect((await releaseFetch(path, { method: "POST" })).status).toBe(401);
  await waitFor(() => expect(api.sent("GET", "/api/session/permissions")).toHaveLength(reads + 1));
  expect(api.navigations()).toEqual([]);
  expect(api.sent("POST", path)[0]?.headers.get("X-Filament-If-Profile")).toBe("ada");

  api.route(permissions, { status: 401 });
  expect((await releaseFetch(path, { method: "POST" })).status).toBe(401);
  await waitFor(() =>
    expect(api.navigations()).toEqual(["/login?next=%2Fsettings%3Fcategory%3Dfilament%23invoice-reading"]),
  );
  expect(document.querySelector("settings-page")).toBeNull();
});

test.each([null, { role: "admin" }, { ...member, printer_ids: [1] }, { ...member, role: "unknown" }])(
  "an unverified permissions answer never admits the Workshop: %p",
  async (body) => {
    const api = fakeApi({ [permissions]: { body } });
    await open();
    expect(within(await screen.findByRole("alert")).getByRole("button", { name: "Retry" })).toBeTruthy();
    expect(document.querySelector("prism3d-frame")).toBeNull();
    expect(api.sent("GET", "/api/printers")).toEqual([]);
  },
);

test.each(["/settings", "/production"])("a guest never mounts a profile-required %s document", async (path) => {
  const api = fakeApi({ [permissions]: { body: guest } });
  await open(path);
  await waitFor(() => expect(api.navigations()).toEqual([`/login?next=${encodeURIComponent(path)}`]));
  expect(screen.queryByRole("navigation")).toBeNull();
  expect(document.querySelector("settings-page,production-page")).toBeNull();
});

test("a temporary verification outage hides Settings until access is confirmed again", async () => {
  const api = fakeApi({ ...settings, [permissions]: { body: admin } });
  await open("/settings");
  const input = await screen.findByRole("textbox", { name: "Home Assistant URL" });
  api.route(permissions, { status: 503 });
  fireEvent(window, new Event("focus"));
  const retry = await accessRetry();
  expect(screen.queryByRole("textbox", { name: "Home Assistant URL" }) === null).toBe(true);
  expect(input.isConnected).toBe(false);
  expect(screen.queryByRole("navigation", { name: "Main" })).toBeNull();
  api.route(permissions, { body: admin });
  fireEvent.click(retry);
  await screen.findByRole("textbox", { name: "Home Assistant URL" });
  expect(screen.queryByRole("main", { name: "Workshop access" })).toBeNull();
  expect(api.navigations()).toEqual([]);
});

test("a temporary verification outage stops the fleet stream until the same visit is verified", async () => {
  const api = fakeApi({ ...fleet, [permissions]: { body: member } });
  const stream = api.stream("/api/printers/events");
  await open();
  const heading = await screen.findByRole("heading", { name: "Printers" });
  const visit = heading.closest("printers-workshop");
  expect(visit !== null).toBe(true);
  await waitFor(() => expect(stream.opened()).toBe(1));

  api.route(permissions, { status: 503 });
  fireEvent(window, new Event("focus"));
  const retry = await accessRetry();
  expect(heading.isConnected).toBe(false);
  expect(screen.queryByRole("heading", { name: "Printers" })).toBeNull();
  expect(stream.opened()).toBe(0);

  api.route(permissions, { body: member });
  fireEvent.click(retry);
  const restored = await screen.findByRole("heading", { name: "Printers" });
  expect(restored.closest("printers-workshop") === visit).toBe(true);
  await waitFor(() => expect(stream.opened()).toBe(1));
});

test("a changed grant reloads instead of reusing the earlier verified view", async () => {
  const api = fakeApi({ ...fleet, [permissions]: { body: member } });
  using reload = spyOn(location, "reload").mockImplementation(() => {});
  await open();
  await screen.findByRole("heading", { name: "Printers" });
  api.route(permissions, { body: { ...member, version: 2, printer_ids: [] } });
  fireEvent(window, new Event("pageshow"));
  await waitFor(() => expect(reload.mock.calls).toEqual([[]]));
  expect(document.querySelector("prism3d-frame")).toBeNull();
});
