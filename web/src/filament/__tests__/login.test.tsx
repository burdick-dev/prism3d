import { expect, test } from "bun:test";
import { render, screen, waitFor } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentRoot } from "../app";
import { FilamentHost, selfHosted } from "../host";
import { spool12 } from "./spool-fixtures";

const spool = "/filament/spools/K7Q2M?from=label";

function standalone() {
  return render(
    <FilamentHost value={selfHosted}>
      <FilamentRoot />
    </FilamentHost>,
  );
}

test("standalone Settings requires a profile even when inventory is open and preserves the deep link", async () => {
  const next = "/settings?category=filament#clients";
  window.history.replaceState(null, "", next);
  const api = fakeApi({ "GET /api/session/permissions": { body: { role: "guest" } } });
  standalone();
  await waitFor(() => expect(api.navigations()).toEqual([`/login?next=${encodeURIComponent(next)}`]));
  expect(screen.queryByRole("heading", { name: "Settings" })).toBeNull();
  expect(api.sent("GET", "/api/people")).toEqual([]);
  expect(api.sent("GET", "/api/ai/providers")).toEqual([]);
  expect(api.sent("GET", "/api/ai/models/invoice")).toEqual([]);
});

test("Guest cannot open an invoice or load the profile’s model choices", async () => {
  window.history.replaceState(null, "", "/filament/invoice");
  const api = fakeApi({ "GET /api/session/permissions": { body: { role: "guest" } } });
  standalone();
  await screen.findByText(/to change filament inventory/);
  expect(screen.queryByRole("group", { name: "Invoice file" })).toBeNull();
  expect(api.sent("GET", "/api/ai/models/invoice")).toEqual([]);
});

test("a signed-in profile opens standalone Settings without starting the inventory app", async () => {
  window.history.replaceState(null, "", "/settings");
  const api = fakeApi({
    "GET /api/session/permissions": { body: { role: "member", profile: "ada", printer_ids: null, version: 0 } },
    "GET /api/people": { body: { you: "ada", people: [], invites: [] } },
  });
  const stream = api.stream("/api/filament/events");
  standalone();
  await screen.findByRole("heading", { name: "Appearance" });
  expect(screen.getByRole("link", { name: "Settings" }).getAttribute("aria-current")).toBe("page");
  expect(api.sent("GET", "/api/filament/spools")).toEqual([]);
  expect(stream.opened()).toBe(0);
});

test("standalone setup works before a session exists", async () => {
  window.history.replaceState(null, "", "/login");
  fakeApi({ "GET /api/sign-in": { body: { passkeys: true, providers: [], setup: true } } });
  standalone();
  await screen.findByRole("heading", { name: "Set up Filament" });
  expect(screen.getByText("Filament by Prism3D")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Set up with a passkey" })).toBeTruthy();
  expect(screen.queryByRole("navigation")).toBeNull();
});

test("standalone sign-in at another address points to Filament on the configured origin", async () => {
  window.history.replaceState(null, "", "/login?next=%2Fsettings");
  fakeApi({
    "GET /api/sign-in": { body: { address: "https://stock.example", passkeys: true, providers: [], setup: false } },
  });
  standalone();
  await screen.findByRole("heading", { name: "Open Filament at stock.example" });
  expect(screen.getByRole("link", { name: "Go to stock.example" }).getAttribute("href")).toBe(
    "https://stock.example/login?next=%2Fsettings",
  );
});

test("required sign-in keeps the spool address and offers the shared login, not another access check", async () => {
  window.history.replaceState(null, "", spool);
  const api = fakeApi({
    "GET /api/session/permissions": { status: 401 },
    "GET /api/sign-in": { body: { passkeys: true, providers: [{ id: "local", name: "Workshop" }], setup: false } },
  });
  const inventory = render(<FilamentRoot />);
  const login = `/login?next=${encodeURIComponent(spool)}`;
  await waitFor(() => expect(api.navigations()).toEqual([login]));
  inventory.unmount();
  window.history.replaceState(null, "", login);
  render(<FilamentRoot />);
  const provider = await screen.findByRole("link", { name: "Continue with Workshop" });
  expect(provider.getAttribute("href")).toBe(`/login/start?provider=local&next=${encodeURIComponent(spool)}`);
  expect(screen.getByRole("button", { name: "Sign in with a passkey" })).toBeTruthy();
  expect(api.navigations()).toEqual([login]);
});

test("open inventory still lets a Guest read the spool and sign in here", async () => {
  window.history.replaceState(null, "", spool);
  fakeApi({
    "GET /api/session/permissions": { body: { role: "guest" } },
    "GET /api/filament/spools/K7Q2M": { body: { ...spool12, holder: null, bought_as: null, lot: null } },
  });
  render(<FilamentRoot />);
  await screen.findByText("640 g");
  expect(screen.queryByRole("region", { name: "Purchase details" })).toBeNull();
  expect(screen.queryByText(/Its own spool/)).toBeNull();
  expect(screen.getByRole("link", { name: "Sign in" }).getAttribute("href")).toBe(
    `/login?next=${encodeURIComponent(spool)}`,
  );
});
