import { expect, test } from "bun:test";
import { act, screen, within } from "@testing-library/react";
import { nth } from "../../../__tests__/items";
import { callback, garage, home, open, path, read, saved, target } from "./fixtures";

const printers = `${path}/printers`;
const check = `POST ${printers}`;
const personal = { id: "a", organization_id: null, name: "Blue", model: "MK4", online: true, state: "Printing" };
const team = { id: "b", organization_id: "org", name: "Green", model: null, online: null, state: null };
const result = { printers: [personal, team, { ...team, id: "c", name: "Yellow", online: false }], truncated: true };

test("retry keeps a private sign-in return only until the first successful account read", async () => {
  const { api, user, show } = open({ status: 503 }, callback);
  api.route(check, { body: result });
  show();
  const retry = await screen.findByRole("button", { name: "Retry" });
  expect(window.location.search + window.location.hash).toBe("?category=general#connected-accounts");
  expect(screen.queryByText(garage.id)).toBeNull();
  expect(api.sent("POST", printers)).toEqual([]);
  api.route(read, { body: saved });
  await user.click(retry);
  const panel = within(await screen.findByRole("dialog", { name: garage.name }));
  await panel.findByRole("button", { name: "Review printers" });
  expect(api.sent("POST", printers).map(({ body }) => body)).toEqual([target]);

  api.route(`POST ${path}/test`, { status: 204 });
  api.route(read, { status: 503 });
  await user.click(panel.getByRole("button", { name: "Test connection" }));
  const refresh = await screen.findByRole("button", { name: "Retry" });
  api.route(read, { body: saved });
  await user.click(refresh);
  await screen.findByRole("group", { name: garage.name });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(api.sent("POST", printers)).toHaveLength(1);
});

test.each([callback, `?category=projects&prusa=connected&prusa_id=${garage.id}#community-accounts`])(
  "a sign-in return checks only the returned account, allows review and forgets the result (%s)",
  async (location) => {
    const { api, user, show } = open({ body: saved }, location);
    api.route(check, { body: result });
    show();
    const panel = within(await screen.findByRole("dialog", { name: garage.name }));
    const review = await panel.findByRole("button", { name: "Review printers" });
    expect(api.sent("POST", printers).map(({ body }) => body)).toEqual([target]);
    expect(window.location.search + window.location.hash).toBe("?category=general#connected-accounts");
    expect(panel.getByText(/3 printers found/i)).toBeTruthy();
    expect(panel.getByText(/partial list/i)).toBeTruthy();
    expect(panel.queryByText("Blue")).toBeNull();
    await user.click(review);
    const mine = within(panel.getByRole("list", { name: "Personal" }));
    const org = within(panel.getByRole("list", { name: /Organization/ }));
    expect(mine.getByText("Blue")).toBeTruthy();
    expect(mine.getByText(/MK4.*Online.*Printing/)).toBeTruthy();
    expect(org.getByText("Green")).toBeTruthy();
    expect(org.getByText("Yellow")).toBeTruthy();
    expect(org.getByText(/Offline/)).toBeTruthy();
    expect(panel.getByRole("button", { name: "Test selected" })).toHaveProperty("disabled", true);
    expect(panel.queryByRole("button", { name: /add|enroll/i })).toBeNull();
    await user.click(panel.getByRole("button", { name: "Not now" }));
    expect(screen.queryByText("Blue")).toBeNull();
    expect(screen.queryByText(/printers found/i)).toBeNull();
    expect(sessionStorage.length).toBe(0);
  },
);

test.each([
  "prusa=connected",
  `prusa=connected&prusa_id=${garage.revision}`,
  `prusa=connected&prusa_id=${garage.id}&prusa_id=${home.id}`,
  `prusa=connected&prusa=failed&prusa_id=${garage.id}`,
  `prusa=connected&prusa_id=${garage.id}&category=projects`,
  `prusa=connected&prusa_id=${home.id}`,
  "prusa=constructor",
])("a spoofed, ambiguous or expired return never certifies a connection (%s)", async (query) => {
  const { api, show } = open(
    { body: { ...saved, connections: [{ ...home, status: "expired" }, garage] } },
    `?category=general&${query}&keep=1#connected-accounts`,
  );
  show();
  expect(await screen.findByText(garage.name)).toBeTruthy();
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText(/success|passed|signed in just now/i)).toBeNull();
  expect(api.sent("POST", printers)).toEqual([]);
  expect(window.location.search).toBe("?category=general&keep=1");
});

test.each(["cancelled", "failed", "rejected", "limited", "stale", "duplicate"])(
  "a %s return explains the issue without checking printers",
  async (outcome) => {
    const { api, show } = open({ body: saved }, `?category=general&prusa=${outcome}#connected-accounts`);
    show();
    expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe(outcome);
    expect(api.sent("POST", printers)).toEqual([]);
  },
);

test("manual discovery handles a throttle, an empty response, and a retry without any automatic check", async () => {
  const { api, show, manage, user } = open();
  show();
  const panel = await manage(home.name);
  expect(api.sent("POST", printers)).toEqual([]);
  api.route(check, { status: 429, body: { error: "private detail" } });
  await user.click(panel.getByRole("button", { name: "Check for new printers" }));
  expect((await panel.findByRole("alert")).getAttribute("data-error")).toBe("limited");
  expect(screen.queryByText(/private detail/)).toBeNull();
  api.route(check, { body: { printers: [], truncated: false } });
  await user.click(panel.getByRole("button", { name: /retry/i }));
  expect(await panel.findByText(/no printers found/i)).toBeTruthy();
  api.route(check, { body: { printers: [personal], truncated: false } });
  await user.click(panel.getByRole("button", { name: /retry/i }));
  expect(await panel.findByText(/1 printer found/i)).toBeTruthy();
  expect(nth(api.sent("POST", printers), 0).body).toEqual({ id: home.id, revision: home.revision });
  api.route(check, { body: { ...result, printers: [{ ...team, name: {} }] } });
  await user.click(panel.getByRole("button", { name: "Check for new printers" }));
  expect(await panel.findByRole("alert")).toBeTruthy();
  expect(panel.queryByText(/printer found/i)).toBeNull();
});

test("a pending check cannot outlive a session change", async () => {
  const { api, show, user, manage } = open();
  show();
  const panel = await manage();
  const pending = Promise.withResolvers<{ body: typeof result }>();
  api.route(check, () => pending.promise);
  await user.click(panel.getByRole("button", { name: "Check for new printers" }));
  expect(await panel.findByText(/checking for printers/i)).toBeTruthy();
  api.route(read, { body: { ...saved, connections: [] } });
  await act(async () => {
    window.dispatchEvent(new Event("focus"));
  });
  expect(await screen.findByText("Not connected")).toBeTruthy();
  await act(async () => pending.resolve({ body: result }));
  expect(screen.queryByText(garage.name)).toBeNull();
  expect(screen.queryByText(/printers found/i)).toBeNull();
});

test("a changed revision during discovery discards the returned printers", async () => {
  const { api, show, user, manage } = open();
  show();
  const panel = await manage();
  api.route(check, { body: result });
  api.route(read, { body: { ...saved, connections: [home] } });
  await user.click(panel.getByRole("button", { name: "Check for new printers" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("stale");
  expect(screen.queryByText(garage.name)).toBeNull();
  expect(screen.queryByText(/printers found/i)).toBeNull();
});

test("restoring a cached page drops private results and never repeats callback discovery", async () => {
  const { api, show, user } = open({ body: saved }, callback);
  api.route(check, { body: result });
  show();
  await user.click(await screen.findByRole("button", { name: "Review printers" }));
  expect(screen.getByText("Blue")).toBeTruthy();
  await act(async () => window.dispatchEvent(new Event("pagehide")));
  expect(Boolean(screen.queryByText("Blue"))).toBe(false);
  api.route(read, { body: { ...saved, connections: [home] } });
  await act(async () => window.dispatchEvent(Object.assign(new Event("pageshow"), { persisted: true })));
  expect(await screen.findByText(home.name)).toBeTruthy();
  expect(Boolean(screen.queryByText(garage.name))).toBe(false);
  expect(api.sent("POST", printers)).toHaveLength(1);
});

test("a refused test clears the previous discovery and shows only guest guidance", async () => {
  const { api, show, user } = open({ body: saved }, callback);
  api.route(check, { body: result });
  show();
  await screen.findByRole("button", { name: "Review printers" });
  api.route(`POST ${path}/test`, { status: 401 });
  await user.click(screen.getByRole("button", { name: "Test connection" }));
  expect(await screen.findByText(/Sign in to Prism3D first/)).toBeTruthy();
  expect(Boolean(screen.queryByText("Blue"))).toBe(false);
  expect(Boolean(screen.queryByText(garage.name))).toBe(false);
});
