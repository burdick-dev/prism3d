import { expect, test } from "bun:test";
import { act, screen, waitFor, within } from "@testing-library/react";
import { nth } from "../../../__tests__/items";
import { authorize, garage, home, open, path, read, saved, target } from "./fixtures";

test("a guest can sign in to Prism3D first without any automatic navigation", async () => {
  const { api, user, show } = open({ status: 401 });
  show();
  expect(await screen.findByText(/Sign in to Prism3D first/)).toBeTruthy();
  expect(api.navigations()).toEqual([]);
  await user.click(screen.getByRole("button", { name: "Sign in to Prism3D" }));
  expect(api.navigations()).toEqual(["/login?next=%2Fsettings%3Fcategory%3Dgeneral%23connected-accounts"]);
});

test("a missing settings key prevents sign-in but not confirmed removal", async () => {
  const { api, user, show, manage } = open({
    body: { enabled: false, connections: [{ ...garage, status: "unavailable" }] },
  });
  show();
  const row = within(await screen.findByRole("group", { name: "Prusa Connect" }));
  expect(row.getByText(/settings key/i)).toBeTruthy();
  expect(row.queryByRole("button", { name: "Connect" })).toBeNull();
  const panel = await manage();
  expect(panel.queryByRole("button", { name: "Test connection" })).toBeNull();
  await user.click(panel.getByRole("button", { name: "Remove connection" }));
  expect(screen.getByText(/revoke.*Prusa/i)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(api.sent("POST", `${path}/disconnect`)).toEqual([]);
  await user.click(panel.getByRole("button", { name: "Remove connection" }));
  api.route(`POST ${path}/disconnect`, { status: 204 });
  api.route(read, { body: { enabled: false, connections: [] } });
  await user.click(screen.getByRole("button", { name: "Remove" }));
  expect(await screen.findByText(/connection removed/i)).toBeTruthy();
  expect(screen.queryByText(garage.name)).toBeNull();
  expect(nth(api.sent("POST", `${path}/disconnect`), 0).body).toEqual(target);
});

test("connect another account using a distinct private name, never a credential", async () => {
  const { api, show, user } = open();
  show();
  const another = within(await screen.findByRole("group", { name: "Another Prusa account" }));
  await user.click(another.getByRole("button", { name: "Connect" }));
  const panel = within(screen.getByRole("dialog", { name: "Prusa account" }));
  const input = panel.getByRole("textbox", { name: "Connection name" });
  expect(panel.queryByLabelText(/password|token|code/i)).toBeNull();
  const start = panel.getByRole("button", { name: "Connect on Prusa’s site" });
  expect(start).toHaveProperty("disabled", true);
  await user.type(input, " home prusa ");
  expect(start).toHaveProperty("disabled", true);
  await user.clear(input);
  await user.type(input, " Studio ");
  api.route(`POST ${path}/connect`, { body: { authorization_url: authorize } });
  await user.click(start);
  await waitFor(() => expect(api.navigations()).toEqual([authorize]));
  const request = nth(api.sent("POST", `${path}/connect`), 0);
  expect(request.body).toEqual({ name: "Studio", return_to: "general" });
  expect(request.headers.get("content-type")).toBe("application/json");
});

test.each(["connected", "expired"])("%s: keeps the grant until the replacement is verified", async (status) => {
  const { api, user, show, manage } = open({ body: { ...saved, connections: [home, { ...garage, status }] } });
  show();
  const panel = await manage();
  expect(panel.getByRole("time").getAttribute("datetime")).toBe("2025-01-01T12:00:00.000Z");
  expect(Boolean(panel.queryByRole("button", { name: "Test connection" }))).toBe(status === "connected");
  const name = status === "connected" ? "Use a different account" : "Reconnect";
  await user.click(panel.getByRole("button", { name }));
  expect(screen.getByText(/current connection/i)).toBeTruthy();
  api.route(`POST ${path}/connect`, { body: { authorization_url: authorize } });
  await user.click(screen.getByRole("button", { name: "Connect on Prusa’s site" }));
  await waitFor(() => expect(api.navigations()).toEqual([authorize]));
  expect(nth(api.sent("POST", `${path}/connect`), 0).body).toEqual({
    ...target,
    name: garage.name,
    return_to: "general",
  });
});

test.each([
  "http://mcp.prusa3d.com/authorize?a=b",
  "https://mcp.prusa3d.com.example/authorize?a=b",
  "https://user@mcp.prusa3d.com/authorize?a=b",
  "https://mcp.prusa3d.com:443/authorize?a=b",
  "https://mcp.prusa3d.com/other/../authorize?a=b",
  `${authorize}#fragment`,
  `${authorize}%XZ`,
  null,
])("rejects a malformed sign-in URL (%s) and keeps it off the screen", async (authorization_url) => {
  const { api, user, show } = open({ body: { enabled: true, connections: [] } });
  show();
  await user.click(await screen.findByRole("button", { name: "Connect" }));
  await user.type(screen.getByRole("textbox", { name: "Connection name" }), "Home");
  api.route(`POST ${path}/connect`, { body: { authorization_url } });
  await user.click(screen.getByRole("button", { name: "Connect on Prusa’s site" }));
  const alert = await screen.findByRole("alert");
  expect(alert.getAttribute("data-error")).toBe("unreachable");
  expect(alert.textContent).not.toContain("authorize"); // allow-text-assert: the untrusted URL is absent
  expect(api.navigations()).toEqual([]);
});

test("a test verifies only this revision and never certifies a replacement", async () => {
  const { api, show, manage, user } = open();
  show();
  const panel = await manage();
  api.route(`POST ${path}/test`, { status: 204 });
  const check = panel.getByRole("button", { name: "Test connection" });
  await user.click(check);
  expect(await panel.findByText("Connection test passed.")).toBeTruthy();
  expect(nth(api.sent("POST", `${path}/test`), 0).body).toEqual(target);
  api.route(read, { body: { ...saved, connections: [{ ...garage, revision: home.revision, name: "New" }] } });
  await user.click(check);
  expect(await screen.findByText("New")).toBeTruthy();
  expect(Boolean(screen.queryByRole("dialog"))).toBe(false);
  expect(screen.queryByText(/passed/i)).toBeNull();
  expect(screen.getByRole("alert").getAttribute("data-error")).toBe("stale");
});

test("a stale removal rereads the connections and requires new confirmation", async () => {
  const { api, show, manage, user } = open();
  show();
  const panel = await manage();
  await user.click(panel.getByRole("button", { name: "Remove connection" }));
  api.route(`POST ${path}/disconnect`, { status: 409 });
  api.route(read, { body: { ...saved, connections: [home] } });
  await user.click(screen.getByRole("button", { name: "Remove" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText(garage.name)).toBeNull();
  expect(screen.getByText(home.name)).toBeTruthy();
});

test("a failed refresh drops private status, and a failed load offers retry", async () => {
  const { api, show, manage, user } = open();
  show();
  const panel = await manage();
  api.route(`POST ${path}/test`, { status: 204 });
  api.route(read, { body: { ...saved, connections: [{ ...garage, revision: "" }] } });
  await user.click(panel.getByRole("button", { name: "Test connection" }));
  const retry = await screen.findByRole("button", { name: /retry/i });
  expect(screen.queryByText(garage.name)).toBeNull();
  api.route(read, { body: saved });
  await user.click(retry);
  expect(await screen.findByText(garage.name)).toBeTruthy();
});

test("returning to Settings cancels a pending handoff from the previous profile", async () => {
  const { api, show, manage, user } = open();
  show();
  const panel = await manage();
  await user.click(panel.getByRole("button", { name: "Use a different account" }));
  const pending = Promise.withResolvers<{ body: { authorization_url: string } }>();
  api.route(`POST ${path}/connect`, () => pending.promise);
  await user.click(screen.getByRole("button", { name: "Connect on Prusa’s site" }));
  expect(await screen.findByText(/opening Prusa/i)).toBeTruthy();
  api.route(read, { status: 401 });
  await act(async () => {
    window.dispatchEvent(new Event("focus"));
  });
  expect(await screen.findByText(/Sign in to Prism3D first/)).toBeTruthy();
  await act(async () => pending.resolve({ body: { authorization_url: authorize } }));
  expect(screen.queryByText(garage.name)).toBeNull();
  expect(api.navigations()).toEqual([]);
});

test.each([
  [409, "prusa_reconnect", "reconnect"],
  [409, "prusa_duplicate", "duplicate"],
  [502, "prusa_rejected", "rejected"],
  [403, "forbidden", "address"],
  [503, "unavailable", "setup"],
] as const)(
  "the %i %s response gives trusted guidance, and the upstream detail is absent",
  async (status, code, shown) => {
    const { api, show, user, manage } = open();
    show();
    const panel = await manage();
    const action = code === "prusa_duplicate" ? "connect" : "test";
    api.route(`POST ${path}/${action}`, { status, body: { code, error: "private detail" } });
    if (action === "connect") {
      await user.click(panel.getByRole("button", { name: "Use a different account" }));
      await user.click(panel.getByRole("button", { name: "Connect on Prusa’s site" }));
    } else {
      await user.click(panel.getByRole("button", { name: "Test connection" }));
    }
    const alert = await screen.findByRole("alert");
    expect(alert.getAttribute("data-error")).toBe(shown);
    expect(alert.textContent).not.toContain("private detail"); // allow-text-assert: the upstream detail is absent
    expect(api.navigations()).toEqual([]);
  },
);
