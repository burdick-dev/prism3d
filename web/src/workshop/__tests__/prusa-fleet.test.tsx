import { expect, jest, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../__tests__/as-admin";
import { WorkshopScreen } from "../screen";
import { printer } from "./fixtures";
import { workshop } from "./workshop-api";

const path = "/api/printers/prusa-connect";
const target = {
  id: "52038799-aa3a-45ca-ad08-125850ea35a2",
  account_id: "e025628b-35c3-48f5-aaf4-e13c8f2c9f7e",
  revision: "d3298caf-16ca-46af-9776-84d5e4e59dcd",
};
const core = {
  ...target,
  name: "Studio Core",
  location: "Office",
  model: "Prusa CORE One",
  connection: "Studio account",
  state: "Printing",
  online: true,
  checked_at: "2026-11-25T18:00:00Z",
};

function open(shared = [printer()]) {
  const api = workshop(shared);
  api.route(`GET ${path}`, { body: { printers: [core] } });
  render(<WorkshopScreen />);
  return api;
}

test("the Prusa return opens its own form and cancellation returns to a fresh fleet", async () => {
  window.history.replaceState(null, "", "/?prusa=cancelled");
  open();
  expect(await screen.findByRole("heading", { name: "Prusa · Prusa Connect" })).toBeTruthy();
  await userEvent.setup().click(screen.getByRole("button", { name: "Cancel" }));
  expect(await screen.findByRole("article", { name: core.name })).toBeTruthy();
});

test("personal snapshots are separate from shared fleet counts, filtering and camera layouts", async () => {
  const user = userEvent.setup();
  open();
  const personal = within(await screen.findByRole("region", { name: "Your Prusa Connect printers" }));
  expect(personal.getByText(/manual refresh/i)).toBeTruthy();
  const card = within(personal.getByRole("article", { name: core.name }));
  expect(card.getByText(core.connection)).toBeTruthy();
  expect(card.getByText(core.location)).toBeTruthy();
  expect(card.getByText(core.model)).toBeTruthy();
  expect(card.getByText("Online")).toBeTruthy();
  expect(card.getByText("Printing")).toBeTruthy();
  expect(card.getByText(/Last checked/).textContent).toContain(new Date(core.checked_at).toLocaleString());
  expect(card.getAllByRole("button").map((button) => button.textContent)).toEqual(["Refresh", "Remove"]);
  expect(card.queryByRole("progressbar")).toBeNull();
  expect(card.queryByText("Temperatures")).toBeNull();
  expect(screen.getByRole("heading", { name: "Shared workshop printers" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "All printers: 1" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Printing: 0" }));
  await user.click(screen.getByRole("button", { name: "Cameras" }));
  expect(screen.queryByRole("heading", { name: "U1" })).toBeNull();
  expect(screen.getByRole("article", { name: core.name })).toBeTruthy();
});

test("only personal printers: no empty workshop prompt, shared filters, or guessed readings", async () => {
  const api = workshop([]);
  const partial = { ...core, location: null, model: null, state: null, online: null };
  api.route(`GET ${path}`, { body: { printers: [partial] } });
  render(<WorkshopScreen />);
  const card = within(await screen.findByRole("article", { name: core.name }));
  expect(card.getByText(/Last checked/)).toBeTruthy();
  expect(card.queryByText(/online|offline|idle|unknown|printing/i)).toBeNull();
  expect(screen.queryByText("No printers yet")).toBeNull();
  expect(screen.queryByRole("group", { name: "Fleet view" })).toBeNull();
  expect(screen.getByRole("button", { name: "Add printer" })).toBeTruthy();
});

test("manual refresh sends only the binding and shows a new reading from Prism3D", async () => {
  const user = userEvent.setup();
  const api = open();
  const refresh = await screen.findByRole("button", { name: "Refresh" });
  const pending = Promise.withResolvers<{ status: number }>();
  api.route(`POST ${path}/refresh`, () => pending.promise);
  await user.click(refresh);
  expect(api.sent("POST", `${path}/refresh`)[0]?.body).toEqual(target);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Refreshing…" }).disabled).toBe(true);
  api.route(`GET ${path}`, { body: { printers: [{ ...core, state: null, online: false }] } });
  await act(async () => pending.resolve({ status: 204 }));
  const card = within(screen.getByRole("article", { name: core.name }));
  expect(await card.findByText("Offline")).toBeTruthy();
  expect(card.queryByText("Printing")).toBeNull();
});

test("a changed binding is re-read, never retried against a replacement account", async () => {
  const api = open();
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Remove" }));
  const replacement = {
    ...core,
    account_id: "6c8500c5-b7f0-413c-87c0-b15361247da0",
    revision: "83c3f495-e150-4298-bd9f-a34007f728aa",
    connection: "Second account",
  };
  api.route(`POST ${path}/remove`, { status: 409 });
  api.route(`GET ${path}`, { body: { printers: [replacement] } });
  await user.click(screen.getByRole("button", { name: "Remove printer" }));
  expect(await screen.findByText(replacement.connection)).toBeTruthy();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  expect(screen.queryByText(core.connection)).toBeNull();
  expect(api.sent("POST", `${path}/remove`).map(({ body }) => body)).toEqual([target]);
});

test("removal asks first, can be cancelled or retried, and leaves the shared fleet alone", async () => {
  const user = userEvent.setup();
  const api = open();
  const remove = await screen.findByRole("button", { name: "Remove" });
  await user.click(remove);
  const dialog = within(screen.getByRole("alertdialog", { name: `Remove ${core.name}?` }));
  expect(dialog.getByText(/only from your profile/)).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(api.sent("POST", `${path}/remove`)).toHaveLength(0);
  await user.click(remove);
  api.route(`POST ${path}/remove`, { status: 500 });
  await user.click(screen.getByRole("button", { name: "Remove printer" }));
  expect(await within(screen.getByRole("alertdialog")).findByRole("alert")).toBeTruthy();
  api.route(`POST ${path}/remove`, { status: 204 });
  api.route(`GET ${path}`, { body: { printers: [] } });
  await user.click(screen.getByRole("button", { name: "Remove printer" }));
  expect(api.sent("POST", `${path}/remove`).at(-1)?.body).toEqual(target);
  await waitFor(() => expect(screen.queryByRole("alertdialog")).toBeNull());
  expect(screen.queryByRole("article", { name: core.name })).toBeNull();
  expect(screen.getByRole("heading", { name: "U1" })).toBeTruthy();
});

test("a throttle keeps the last check, but a lost session discards it even while the new read is pending", async () => {
  const user = userEvent.setup();
  const api = open();
  api.route(`POST ${path}/refresh`, { status: 429 });
  await user.click(await screen.findByRole("button", { name: "Refresh" }));
  expect((await screen.findByRole("alert")).textContent).toMatch(/try again later/i);
  expect(screen.getByText(/Last checked/)).toBeTruthy();
  api.route(`POST ${path}/refresh`, { status: 401 });
  api.route(`GET ${path}`, () => new Promise(() => {}));
  await user.click(screen.getByRole("button", { name: "Refresh" }));
  await waitFor(() => expect(screen.queryByText(core.connection)).toBeNull());
  expect(screen.getByRole("heading", { name: "U1" })).toBeTruthy();
  expect(api.navigations()).toEqual([]);
});

test("the local list rechecks access even with an open workshop stream, without polling Prusa", async () => {
  jest.useFakeTimers();
  try {
    const api = workshop();
    api.route(`GET ${path}`, { body: { printers: [core] } });
    const stream = api.stream("/api/printers/events");
    const { unmount } = render(<WorkshopScreen />);
    await act(async () => {});
    expect(screen.getByText(core.connection)).toBeTruthy();
    await act(async () => stream.open());
    api.route(`GET ${path}`, { status: 401 });
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(screen.queryByText(core.connection)).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByRole("heading", { name: "U1" })).toBeTruthy();
    expect(api.navigations()).toEqual([]);
    expect(api.sent("POST", `${path}/refresh`)).toHaveLength(0);
    const checks = api.sent("GET", path).length;
    unmount();
    await act(async () => jest.advanceTimersByTime(10_000));
    expect(api.sent("GET", path)).toHaveLength(checks);
  } finally {
    jest.useRealTimers();
  }
});

test("focus removes personal details and confirmation before verifying, ignoring late old responses", async () => {
  const api = open();
  await userEvent.setup().click(await screen.findByRole("button", { name: "Remove" }));
  const pending = Promise.withResolvers<{ body: { printers: (typeof core)[] } }>();
  api.route(`GET ${path}`, () => pending.promise);
  await act(async () => window.dispatchEvent(new Event("focus")));
  expect(screen.queryByText(core.connection)).toBeNull();
  expect(screen.queryByRole("alertdialog")).toBeNull();
  api.route(`GET ${path}`, { body: { printers: [{ ...core, name: "Other printer", connection: "Other account" }] } });
  await act(async () => document.dispatchEvent(new Event("visibilitychange")));
  await screen.findByText("Other account");
  await act(async () => pending.resolve({ body: { printers: [core] } }));
  expect(screen.queryByText(core.connection)).toBeNull();
  expect(screen.getByText("Other account")).toBeTruthy();
});

test("page hide clears private data; a failed restore can retry without showing an old list", async () => {
  const api = open([]);
  await screen.findByText(core.connection);
  await act(async () => window.dispatchEvent(new Event("pagehide")));
  expect(screen.queryByText(core.connection)).toBeNull();
  api.route(`GET ${path}`, { status: 500 });
  await act(async () => window.dispatchEvent(Object.assign(new Event("pageshow"), { persisted: true })));
  expect((await screen.findByRole("alert")).textContent).toMatch(/Prusa Connect/);
  expect(screen.queryByText(core.connection)).toBeNull();
  expect(screen.queryByText("No printers yet")).toBeNull();
  api.route(`GET ${path}`, { status: 404 });
  await userEvent.setup().click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByText("No printers yet")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
});

test("a late manual check cannot bring private details back after page hide", async () => {
  const api = open();
  const pending = Promise.withResolvers<{ status: number }>();
  api.route(`POST ${path}/refresh`, () => pending.promise);
  await userEvent.setup().click(await screen.findByRole("button", { name: "Refresh" }));
  await act(async () => window.dispatchEvent(new Event("pagehide")));
  await act(async () => pending.resolve({ status: 204 }));
  expect(screen.queryByText(core.connection)).toBeNull();
});

test.each([{ online: "no" }, { checked_at: "never" }, { revision: null }, { state: 0 }])(
  "a malformed snapshot is not shown as a real reading: %o",
  async (invalid) => {
    const api = workshop();
    api.route(`GET ${path}`, { body: { printers: [{ ...core, ...invalid }] } });
    render(<WorkshopScreen />);
    expect((await screen.findByRole("alert")).textContent).toMatch(/Prusa Connect/);
    expect(screen.queryByText(core.connection)).toBeNull();
    expect(screen.getByRole("heading", { name: "U1" })).toBeTruthy();
  },
);
