import { expect, test } from "bun:test";
import { render, screen, waitFor } from "@testing-library/react";
import { fakeApi } from "../../__tests__/fake-api";
import { FilamentRoot } from "../app";
import { spool12 } from "./spool-fixtures";

const spool = "/filament/spools/K7Q2M?from=label";

test("standalone setup works before a session exists", async () => {
  window.history.replaceState(null, "", "/login");
  fakeApi({ "GET /api/sign-in": { body: { passkeys: true, providers: [], setup: true } } });
  render(<FilamentRoot />);
  await screen.findByRole("heading", { name: "Set up this workshop" });
  expect(screen.getByRole("button", { name: "Set up with a passkey" })).toBeTruthy();
  expect(screen.queryByRole("navigation")).toBeNull();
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
