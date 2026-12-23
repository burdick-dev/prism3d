import { expect, jest, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { act, render, screen, waitFor, within } from "../../__tests__/as-admin";
import { successfulPrinterList } from "../data/query";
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
  state: "PRINTING",
  online: true,
  checked_at: "2026-11-25T18:00:00Z",
};

function open(shared = [printer()]) {
  const api = workshop(shared);
  api.route(`GET ${path}`, { body: { printers: [core] } });
  render(<WorkshopScreen />);
  return api;
}

function card() {
  return within(screen.getByRole("article", { name: core.name }));
}

async function chooseAction(user: ReturnType<typeof userEvent.setup>, action: "Edit printer" | "Remove printer") {
  await user.click(await screen.findByRole("button", { name: `Actions for ${core.name}` }));
  await user.click(screen.getByRole("button", { name: action }));
}

test("the Prusa return opens its own form and cancellation returns to a fresh fleet", async () => {
  window.history.replaceState(null, "", "/?prusa=cancelled");
  open();
  expect(await screen.findByRole("heading", { name: "Prusa · Prusa Connect" })).toBeTruthy();
  await userEvent.setup().click(screen.getByRole("button", { name: "Cancel" }));
  expect(await screen.findByRole("article", { name: core.name })).toBeTruthy();
});

test("one fleet counts and filters the saved Prusa check alongside shared printers", async () => {
  const user = userEvent.setup();
  open();
  const snapshot = within(await screen.findByRole("article", { name: core.name }));
  expect(snapshot.getByRole("heading", { name: core.name })).toBeTruthy();
  expect(snapshot.getByText("Prusa Connect")).toBeTruthy();
  expect(snapshot.getByText(core.model)).toBeTruthy();
  expect(snapshot.getByText("Printing")).toBeTruthy();
  expect(snapshot.queryByText("PRINTING")).toBeNull();
  expect(snapshot.getByText(/Last checked/).textContent).toContain(new Date(core.checked_at).toLocaleString());
  expect(snapshot.queryByRole("progressbar")).toBeNull();
  expect(snapshot.queryByText("Temperatures")).toBeNull();
  expect(snapshot.queryByRole("button", { name: /pause|stop|light|camera/i })).toBeNull();
  expect(screen.getByRole("button", { name: "All printers: 2" })).toBeTruthy();
  expect(screen.getByRole("heading", { name: "2 printers" })).toBeTruthy();
  // The change stream and shared controls must still see only the local printer.
  expect(successfulPrinterList()).toEqual([printer()]);
  await user.click(screen.getByRole("button", { name: "Printing: 1" }));
  expect(screen.getByRole("heading", { name: "1 printer" })).toBeTruthy();
  expect(screen.queryByRole("heading", { name: "U1" })).toBeNull();
  expect(screen.getByRole("article", { name: core.name })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Idle: 1" }));
  expect(screen.getByRole("heading", { name: "U1" })).toBeTruthy();
  expect(screen.queryByRole("article", { name: core.name })).toBeNull();
});

test("search matches a private printer's name or model across status filters, then restores the filter", async () => {
  const user = userEvent.setup();
  open();
  await screen.findByRole("article", { name: core.name });
  await user.click(screen.getByRole("button", { name: "Idle: 1" }));
  const search = screen.getByRole("textbox", { name: "Find a printer" });
  for (const query of ["studio c", "core ONE"]) {
    await user.type(search, query);
    expect(screen.getByRole("heading", { name: "1 printer found" })).toBeTruthy();
    expect(screen.getByRole("article", { name: core.name })).toBeTruthy();
    expect(screen.queryByRole("heading", { name: "U1" })).toBeNull();
    await user.clear(search);
    expect(screen.queryByRole("article", { name: core.name })).toBeNull();
  }
  await user.type(search, "U1");
  expect(screen.getByRole("heading", { name: "U1" })).toBeTruthy();
  expect(screen.queryByRole("article", { name: core.name })).toBeNull();
});

test("a saved print shows reported estimates and read-only temperatures without a live session", async () => {
  const user = userEvent.setup();
  const api = workshop([]);
  const telemetry = {
    firmware: "6.2.0",
    nozzle_diameter_mm: 0.4,
    nozzle_temperature_c: 214.6,
    nozzle_target_temperature_c: 215,
    bed_temperature_c: 54.2,
    bed_target_temperature_c: 60,
    progress_percent: 46.5,
    time_remaining_seconds: 3900,
    estimated_end: "2026-11-25T19:05:00Z",
  };
  api.route(`GET ${path}`, { body: { printers: [{ ...core, telemetry }] } });
  render(<WorkshopScreen />);
  await screen.findByRole("article", { name: core.name });
  expect(card().getByRole("progressbar").getAttribute("aria-valuenow")).toBe("46.5");
  expect(card().getByText("1 h 5 m left")).toBeTruthy();
  expect(
    card()
      .getByText(/Est. finish/)
      .querySelector("time")?.dateTime,
  ).toBe(telemetry.estimated_end);
  expect(card().getByText("215°")).toBeTruthy();
  expect(card().getByText("at 215°")).toBeTruthy();
  expect(card().getByText("54°")).toBeTruthy();
  expect(card().getByText("→ 60°")).toBeTruthy();
  expect(card().getByText("0.4 mm")).toBeTruthy();
  expect(card().getByText("6.2.0")).toBeTruthy();
  expect(card().queryByRole("button", { name: /nozzle|bed|pause|stop|set temperature/i })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Compact" }));
  expect(card().queryByText("Temperatures")).toBeNull();
  expect(card().getByRole("progressbar")).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Cameras" }));
  expect(card().getByText(/Printing · 46.5% · 1 h 5 m left/)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Cards" }));
  api.route(`POST ${path}/refresh`, { status: 204 });
  api.route(`GET ${path}`, { body: { printers: [{ ...core, state: "IDLE", telemetry: null }] } });
  await user.click(card().getByRole("button", { name: "Refresh" }));
  await card().findByText("Idle");
  expect(card().queryByRole("progressbar")).toBeNull();
  expect(card().queryByText("Temperatures")).toBeNull();
  expect(card().queryByText(/Est. finish/)).toBeNull();
});

test("a partial report preserves zero values and drops invalid optional readings", async () => {
  const api = workshop([]);
  const telemetry = {
    progress_percent: 0,
    time_remaining_seconds: 0,
    estimated_end: "not a date",
    nozzle_temperature_c: 0,
    nozzle_target_temperature_c: 0,
    bed_temperature_c: "60",
    firmware: {},
    nozzle_diameter_mm: -1,
  };
  api.route(`GET ${path}`, { body: { printers: [{ ...core, telemetry }] } });
  render(<WorkshopScreen />);
  await screen.findByRole("article", { name: core.name });
  expect(card().getByRole("progressbar").getAttribute("aria-valuenow")).toBe("0");
  expect(card().getByText("<1 m left")).toBeTruthy();
  expect(card().getByText("0°")).toBeTruthy();
  expect(card().getByText("off")).toBeTruthy();
  expect(card().queryByText(/bed|firmware|diameter|Est. finish/i)).toBeNull();
});

test("the model, brand and location groups include private printers", async () => {
  const user = userEvent.setup();
  open();
  const by = await screen.findByRole("combobox", { name: "Group by" });
  for (const [group, label] of [
    ["Printer model", core.model],
    ["Brand", "Prusa"],
    ["Location", core.location],
  ] as const) {
    await user.selectOptions(by, group);
    const region = within(screen.getByRole("region", { name: label }));
    expect(region.getByRole("article", { name: core.name })).toBeTruthy();
    expect(region.queryByRole("heading", { name: "U1" })).toBeNull();
  }
});

test("a private Only show label disappears with its card while rechecking access", async () => {
  const user = userEvent.setup();
  const api = open();
  await user.selectOptions(await screen.findByRole("combobox", { name: "Group by" }), "Location");
  await user.selectOptions(screen.getByRole("combobox", { name: "Only show" }), core.location);
  expect(screen.getByText(`Only show: ${core.location}`)).toBeTruthy();
  expect(screen.queryByRole("heading", { name: "U1" })).toBeNull();
  api.route(`GET ${path}`, () => new Promise(() => {}));
  await act(async () => window.dispatchEvent(new Event("focus")));
  expect(screen.queryByText(/Office/)).toBeNull();
  expect(screen.queryByRole("article", { name: core.name })).toBeNull();
  expect(screen.getByRole("button", { name: "All printers: 1" })).toBeTruthy();
  expect(screen.queryByRole("heading", { name: "U1" })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Show all locations" }));
  expect(screen.getByRole("heading", { name: "U1" })).toBeTruthy();
});

test("Cards and Compact remember independent Prusa details, keeping the check available when collapsed", async () => {
  const user = userEvent.setup();
  open();
  await screen.findByRole("article", { name: core.name });
  function expectDetails(expanded: boolean) {
    const snapshot = card();
    expect(Boolean(snapshot.queryByText(core.connection))).toBe(expanded);
    expect(Boolean(snapshot.queryByText(core.location))).toBe(expanded);
    expect(snapshot.getByRole("button", { name: "Refresh" })).toBeTruthy();
    expect(snapshot.getByText("Printing")).toBeTruthy();
  }
  expectDetails(true);
  await user.click(card().getByRole("button", { name: `Hide details, ${core.name}` }));
  expectDetails(false);
  await user.click(screen.getByRole("button", { name: "Compact" }));
  expectDetails(false);
  await user.click(card().getByRole("button", { name: `Show details, ${core.name}` }));
  expectDetails(true);
  await user.click(screen.getByRole("button", { name: "Cards" }));
  expectDetails(false);
  await user.click(screen.getByRole("button", { name: "Compact" }));
  expectDetails(true);
});

test("Cameras opens the private card from its No camera row and returns without checking Prusa", async () => {
  const user = userEvent.setup();
  const api = open([]);
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  expect(card().getByText("No camera")).toBeTruthy();
  expect(card().queryByText(core.connection)).toBeNull();
  await user.click(card().getByRole("button", { name: `Show full card, ${core.name}` }));
  expect(card().getByText(core.connection)).toBeTruthy();
  expect(card().getByRole("button", { name: "Refresh" })).toBeTruthy();
  await user.click(card().getByRole("button", { name: `Return to camera, ${core.name}` }));
  expect(card().getByText("No camera")).toBeTruthy();
  expect(api.sent("POST", `${path}/refresh`)).toHaveLength(0);
});

test("a lone private printer with no status has fleet controls but no guessed readings", async () => {
  const api = workshop([]);
  const partial = { ...core, location: null, model: null, state: null, online: null };
  api.route(`GET ${path}`, { body: { printers: [partial] } });
  render(<WorkshopScreen />);
  const snapshot = within(await screen.findByRole("article", { name: core.name }));
  expect(snapshot.getByText(/Last checked/)).toBeTruthy();
  expect(snapshot.getByText("Status unavailable")).toBeTruthy();
  expect(snapshot.queryByText(/online|offline|idle|unknown|printing/i)).toBeNull();
  expect(screen.queryByText("No printers yet")).toBeNull();
  expect(screen.getByRole("group", { name: "Fleet view" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "All printers: 1" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Idle: 0" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Add printer" })).toBeTruthy();
});

test("manual refresh sends only the binding and shows a new reading from Prism3D", async () => {
  const user = userEvent.setup();
  const api = open();
  const snapshot = within(await screen.findByRole("article", { name: core.name }));
  const refresh = snapshot.getByRole("button", { name: "Refresh" });
  const pending = Promise.withResolvers<{ status: number }>();
  api.route(`POST ${path}/refresh`, () => pending.promise);
  await user.click(refresh);
  expect(api.sent("POST", `${path}/refresh`)[0]?.body).toEqual(target);
  expect(screen.getByRole<HTMLButtonElement>("button", { name: "Refreshing…" }).disabled).toBe(true);
  api.route(`GET ${path}`, { body: { printers: [{ ...core, state: null, online: false }] } });
  await act(async () => pending.resolve({ status: 204 }));
  await screen.findByRole("button", { name: "Offline: 1" });
  expect(card().getByText("Offline")).toBeTruthy();
  expect(card().queryByText("Printing")).toBeNull();
  expect(screen.getByRole("button", { name: "Printing: 0" })).toBeTruthy();
  await user.click(screen.getByRole("checkbox", { name: "Hide offline" }));
  expect(screen.queryByRole("article", { name: core.name })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Offline: 1" }));
  expect(screen.getByRole("article", { name: core.name })).toBeTruthy();
});

test("editing a private printer saves only its name and location against the current binding", async () => {
  const user = userEvent.setup();
  const api = open();
  await chooseAction(user, "Edit printer");
  const dialog = within(screen.getByRole("dialog", { name: "Edit printer" }));
  const name = dialog.getByRole<HTMLInputElement>("textbox", { name: "Name" });
  const location = dialog.getByRole<HTMLInputElement>("textbox", { name: "Location" });
  expect(name.value).toBe(core.name);
  expect(location.value).toBe(core.location);
  const changes = { name: "Comet", location: "Loft" };
  await user.clear(name);
  await user.type(name, changes.name);
  await user.clear(location);
  await user.type(location, changes.location);
  api.route(`POST ${path}/edit`, { status: 204 });
  api.route(`GET ${path}`, { body: { printers: [{ ...core, ...changes }] } });
  await user.click(dialog.getByRole("button", { name: "Save changes" }));
  const updated = within(await screen.findByRole("article", { name: changes.name }));
  expect(updated.getByText(changes.location)).toBeTruthy();
  expect(screen.queryByRole("dialog", { name: "Edit printer" })).toBeNull();
  expect(screen.getByRole("heading", { name: "U1" })).toBeTruthy();
  expect(api.sent("POST", `${path}/edit`)[0]?.body).toEqual({ ...target, ...changes });
});

test("an edit failure preserves the draft for retry, but a new visit drops it", async () => {
  const user = userEvent.setup();
  const api = open();
  await chooseAction(user, "Edit printer");
  const dialog = within(screen.getByRole("dialog", { name: "Edit printer" }));
  const name = dialog.getByRole("textbox", { name: "Name" });
  const save = dialog.getByRole<HTMLButtonElement>("button", { name: "Save changes" });
  await user.clear(name);
  await user.type(name, " ");
  expect(save.disabled).toBe(true);
  await user.type(name, "Orbit ");
  await user.clear(dialog.getByRole("textbox", { name: "Location" }));
  api.route(`POST ${path}/edit`, { status: 500 });
  await user.click(save);
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("edit_failed");
  expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Name" }).value).toBe(" Orbit ");
  expect(api.sent("POST", `${path}/edit`)[0]?.body).toEqual({ ...target, name: "Orbit", location: null });
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("alert")).toBeNull();
  await chooseAction(user, "Edit printer");
  expect(screen.getByDisplayValue(core.name)).toBeTruthy();
  api.route(`GET ${path}`, { status: 401 });
  await act(async () => window.dispatchEvent(new Event("focus")));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.queryByText(core.name)).toBeNull();
});

test("hiding camera-less rows preserves the printing count and lets you clear a private group", async () => {
  const user = userEvent.setup();
  const api = open();
  api.route("GET /api/printers/camera-preferences", {
    body: {
      live_feeds: "all",
      max_live_feeds: 2,
      snapshot_interval_seconds: 10,
      show_without_camera: false,
      profile_scope: "scope",
    },
  });
  await user.selectOptions(await screen.findByRole("combobox", { name: "Group by" }), "Location");
  await user.selectOptions(screen.getByRole("combobox", { name: "Only show" }), core.location);
  await user.click(screen.getByRole("button", { name: "Printing: 1" }));
  await user.click(screen.getByRole("button", { name: "Cameras" }));
  expect(await screen.findByText(/1 without a camera hidden/)).toBeTruthy();
  expect(screen.queryByText("No printers are printing")).toBeNull();
  expect(screen.getByRole("button", { name: "Printing: 1" })).toBeTruthy();
  expect(screen.queryByRole("article", { name: core.name })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Show all groups" }));
  expect(screen.queryByText(/Only show:/)).toBeNull();
  expect(screen.queryByText("No printers are printing")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Cards" }));
  expect(card().getByText(core.connection)).toBeTruthy();
});

test("a changed binding is re-read, never retried against a replacement account", async () => {
  const api = open();
  const user = userEvent.setup();
  await chooseAction(user, "Remove printer");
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
  await chooseAction(user, "Remove printer");
  const dialog = within(screen.getByRole("alertdialog", { name: `Remove ${core.name}?` }));
  expect(dialog.getByText(/only from your profile/)).toBeTruthy();
  await user.click(dialog.getByRole("button", { name: "Cancel" }));
  expect(api.sent("POST", `${path}/remove`)).toHaveLength(0);
  await chooseAction(user, "Remove printer");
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
  expect(screen.getByRole("button", { name: "All printers: 1" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Printing: 0" })).toBeTruthy();
});

test("a throttle keeps the last check, but a lost session discards it even while the new read is pending", async () => {
  const user = userEvent.setup();
  const api = open();
  api.route(`POST ${path}/refresh`, { status: 429 });
  await user.click(await screen.findByRole("button", { name: "Refresh" }));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("refresh_failed");
  expect(screen.getByText(/Last checked/)).toBeTruthy();
  api.route(`POST ${path}/refresh`, { status: 401 });
  api.route(`GET ${path}`, () => new Promise(() => {}));
  await user.click(screen.getByRole("button", { name: "Refresh" }));
  await waitFor(() => expect(screen.queryByText(core.connection)).toBeNull());
  expect(screen.queryByRole("article", { name: core.name })).toBeNull();
  expect(screen.getByRole("button", { name: "All printers: 1" })).toBeTruthy();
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
  await chooseAction(userEvent.setup(), "Remove printer");
  expect(screen.getByRole("alertdialog", { name: `Remove ${core.name}?` })).toBeTruthy();
  const pending = Promise.withResolvers<{ body: { printers: (typeof core)[] } }>();
  api.route(`GET ${path}`, () => pending.promise);
  await act(async () => window.dispatchEvent(new Event("focus")));
  expect(screen.queryByText(core.connection)).toBeNull();
  expect(screen.queryByRole("article", { name: core.name })).toBeNull();
  expect(screen.getByRole("button", { name: "Printing: 0" })).toBeTruthy();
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
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("prusa_list_unavailable");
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
    expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("prusa_list_unavailable");
    expect(screen.queryByText(core.connection)).toBeNull();
    expect(screen.getByRole("heading", { name: "U1" })).toBeTruthy();
  },
);
