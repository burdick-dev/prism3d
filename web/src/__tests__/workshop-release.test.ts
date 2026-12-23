import { afterEach, expect, spyOn, test } from "bun:test";
import { fireEvent, screen, waitFor } from "@testing-library/dom";
import { mountWorkshopRelease } from "../workshop-release";
import { fakeApi } from "./fake-api";
import { inComposition } from "./lit-document";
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

test("Workshop opens the owner fleet with the correct navigation selected", async () => {
  fakeApi({ ...fleet, [permissions]: { body: admin } });
  await open();
  await screen.findByRole("heading", { name: "No printers yet" });
  expect(document.getElementsByTagName("main")).toHaveLength(1);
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

test("Settings returns to the exact bookmark if its verified session expires", async () => {
  const api = fakeApi({ ...settings, [permissions]: { body: admin } });
  await open("/settings?category=filament#invoice-reading");
  const link = await screen.findByRole("link", { name: "Settings" });
  await screen.findByRole("navigation", { name: "Settings categories" });
  expect(link.getAttribute("aria-current")).toBe("page");
  api.route(permissions, { status: 401 });
  fireEvent(window, new Event("prism3d:refresh-access"));
  await waitFor(() =>
    expect(api.navigations()).toEqual(["/login?next=%2Fsettings%3Fcategory%3Dfilament%23invoice-reading"]),
  );
  expect(document.querySelector("settings-page")).toBeNull();
});

test.each(["/settings", "/production"])("a guest never mounts a profile-required %s document", async (path) => {
  const api = fakeApi({ [permissions]: { body: guest } });
  await open(path);
  await waitFor(() => expect(api.navigations()).toEqual([`/login?next=${encodeURIComponent(path)}`]));
  expect(screen.queryByRole("navigation")).toBeNull();
  expect(document.querySelector("settings-page,production-page")).toBeNull();
});

test("a temporary verification outage hides a Settings draft and restores the same editor on retry", async () => {
  const api = fakeApi({
    ...settings,
    [permissions]: { body: admin },
    "GET /api/settings/home-assistant": { body: { url: null, token_saved: false } },
  });
  await open("/settings");
  const input = await screen.findByRole<HTMLInputElement>("textbox", { name: "Home Assistant URL" });
  fireEvent.input(input, { target: { value: "https://fixture.invalid" } });
  api.route(permissions, { status: 503 });
  fireEvent(window, new Event("focus"));
  await screen.findByRole("alert");
  expect(screen.queryByRole("textbox", { name: "Home Assistant URL" })).toBeNull();
  expect(input.isConnected).toBe(true);
  api.route(permissions, { body: admin });
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  expect((await screen.findByRole("textbox", { name: "Home Assistant URL" })) === input).toBe(true);
  expect(input.value).toBe("https://fixture.invalid");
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
