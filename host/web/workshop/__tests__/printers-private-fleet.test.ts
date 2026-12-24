import { afterEach, expect, jest, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { printerFixture } from "../../../../apps/printers/web/src/fleet-data/__tests__/printer-fixture";
import type { Printer } from "../../../../apps/printers/web/src/fleet-data/printers";
import type { PrusaPrinter } from "../../../../apps/printers/web/src/fleet-data/prusa-fleet";
import { placePublished, setReleaseSession } from "../../src/release/document";
import { fakeApi } from "./fake-api";

const list = "GET /api/printers";
const display = "GET /api/printers/display-preference";
const privateList = "/api/printers/prusa-connect";
const poll = `${privateList}/poll`;
const bench = printerFixture({ name: "Bench", location: "Lab" });
const prusaModel = { id: "core-one", name: "Prusa CORE One", brand: "Prusa", protocol: "prusalink" } as const;
const localCore = printerFixture({
  id: "10000000-0000-4000-8000-000000000004",
  connection_revision: "10000000-0000-4000-8000-000000000005",
  model: { ...bench.model, ...prusaModel },
});
const snapshot: PrusaPrinter = {
  id: "10000000-0000-4000-8000-000000000001",
  account_id: "10000000-0000-4000-8000-000000000002",
  revision: "10000000-0000-4000-8000-000000000003",
  name: "Studio Core",
  location: "Private studio",
  model: "COREONE",
  connection: "Studio account",
  state: "PRINTING",
  online: true,
  checked_at: "2026-11-25T18:00:00Z",
  telemetry: { progress_percent: 46, time_remaining_seconds: 900 },
};
const binding = { account_id: snapshot.account_id, revision: snapshot.revision };
const linked = {
  ...snapshot,
  local_id: localCore.id,
  local_revision: localCore.connection_revision,
  checked_at: null,
} satisfies PrusaPrinter;
const mounted: HTMLElement[] = [];
const settle = () => new Promise<void>((resolve) => setImmediate(resolve));
const saved = (...printers: PrusaPrinter[]) => ({ body: { printers } });
const preference = (layout: "cards" | "compact") => ({ body: { default_view: layout, profile_scope: "fixture" } });

afterEach(() => {
  for (const node of mounted.splice(0)) node.remove();
  if (jest.isFakeTimers()) jest.useRealTimers();
});

async function mount(
  printers: readonly Printer[],
  routes: Parameters<typeof fakeApi>[0] = {},
  tag: "printers-fleet" | "printers-workshop" = "printers-fleet",
  attributes: readonly string[] = [],
) {
  const api = fakeApi({
    [list]: { body: printers },
    "GET /api/printer-models": { body: [bench.model, { ...bench.model, ...prusaModel }] },
    ...routes,
  });
  const stream = api.stream("/api/printers/events");
  const node = await placePublished("printers", tag);
  for (const attribute of attributes) node.setAttribute(attribute, "");
  mounted.push(node);
  document.body.append(node);
  return { api, node, page: within(node), stream };
}

type Page = ReturnType<typeof within>;
const names = (page: Page) =>
  page.queryAllByRole("article").map((article: HTMLElement) => article.getAttribute("aria-label"));
const card = (page: Page, name: string) => within(page.getByRole("article", { name }));
const click = (page: Page, name: string) => fireEvent.click(page.getByRole("button", { name }));
const choose = (page: Page, name: string, value: string) =>
  fireEvent.change(page.getByRole("combobox", { name }), { target: { value } });
const shown = (page: Page, ...expected: string[]) => waitFor(() => expect(names(page)).toEqual(expected));
const pressed = (page: Page, name: string) => page.getByRole("button", { name }).getAttribute("aria-pressed");

test("an empty fleet keeps the view switch and only offers setup to an admin", async () => {
  const pending = Promise.withResolvers<{ body: Printer[] }>();
  const { page } = await mount([], { [list]: () => pending.promise });
  await page.findByRole("status");
  expect(page.queryByRole("heading", { name: "No printers yet" })).toBeNull();
  pending.resolve({ body: [] });
  await page.findByRole("heading", { name: "No printers yet" });
  expect(page.queryByRole("status")).toBeNull();
  expect(page.getAllByRole("button", { name: "Add printer" })).toHaveLength(2);
  setReleaseSession({ epoch: 1, access: { role: "guest" } });
  await waitFor(() => expect(page.queryByRole("button", { name: "Add printer" })).toBeNull());
  await page.findByRole("heading", { name: "No printers yet" });
  expect(within(page.getByRole("group", { name: "Fleet view" })).getAllByRole("button")).toHaveLength(3);
});

test("an active job that requires action is counted under Attention, not Printing", async () => {
  const blocked = printerFixture({
    id: "blocked",
    name: "Blocked",
    job_state: "printing",
    errors: [
      {
        message: "filament.ran_out",
        category: "filament",
        level: "act",
        place: "job",
        title: "Filament ran out",
        detail: "Load filament before resuming.",
      },
    ],
  });
  const { page } = await mount([bench, blocked], { [`GET ${privateList}`]: saved(snapshot) });
  await shown(page, "Blocked", "Studio Core", "Bench");
  click(page, "Needs attention: 1");
  await shown(page, "Blocked");
  expect(page.queryByRole("combobox", { name: "Group by" })).toBeNull();
  click(page, "Printing: 1");
  await shown(page, "Studio Core");
  expect(pressed(page, "Printing: 1")).toBe("true");
});

test("Hide offline only applies to All and offers recovery when every printer is hidden", async () => {
  const { page } = await mount([{ ...bench, status: "unavailable" }]);
  await shown(page, "Bench");
  fireEvent.click(page.getByRole("checkbox", { name: "Hide offline" }));
  await page.findByRole("button", { name: "Show offline printers" });
  expect(names(page)).toEqual([]);
  click(page, "Offline: 1");
  await shown(page, "Bench");
  expect(page.queryByRole("checkbox", { name: "Hide offline" })).toBeNull();
  click(page, "All printers: 1");
  fireEvent.click(await page.findByRole("button", { name: "Show offline printers" }));
  await shown(page, "Bench");
  expect(page.getByRole("checkbox", { name: "Hide offline" })).toHaveProperty("checked", false);
});

test("Printing sorts by all four time orders and keeps unknown estimates last", async () => {
  const long = printerFixture({
    id: "long",
    name: "Long",
    job_state: "printing",
    remaining_seconds: 600,
    print_duration: 6000,
  });
  const short = printerFixture({
    id: "short",
    name: "Short",
    job_state: "printing",
    remaining_seconds: 1800,
    print_duration: 400,
  });
  const remainder = printerFixture({
    id: "remainder",
    name: "Remainder",
    job_state: "printing",
    remaining_seconds: 10,
  });
  const inferred = printerFixture({
    id: "inferred",
    name: "Inferred",
    job_state: "printing",
    job_progress: 0.5,
    print_duration: 500,
  });
  const { page } = await mount([long, short, remainder, inferred], { [`GET ${privateList}`]: saved(snapshot) });
  await page.findByRole("button", { name: "Printing: 5" });
  expect(page.queryByRole("combobox", { name: "Sort printing jobs" })).toBeNull();
  click(page, "Printing: 5");
  await shown(page, "Remainder", "Inferred", "Long", "Studio Core", "Short");
  for (const [sort, order] of [
    ["latest", ["Short", "Studio Core", "Long", "Inferred", "Remainder"]],
    ["shortest", ["Inferred", "Short", "Long", "Remainder", "Studio Core"]],
    ["longest", ["Long", "Short", "Inferred", "Remainder", "Studio Core"]],
    ["soonest", ["Remainder", "Inferred", "Long", "Studio Core", "Short"]],
  ] as const) {
    choose(page, "Sort printing jobs", sort);
    await shown(page, ...order);
  }
});

test("a private printer joins its catalog model and brand groups; missing locations sort last", async () => {
  const spare = printerFixture({ id: "spare", name: "Spare", model: { ...bench.model, ...prusaModel } });
  const { page } = await mount([spare, bench], { [`GET ${privateList}`]: saved(snapshot) });
  await shown(page, "Studio Core", "Bench", "Spare");
  for (const [group, label, expected] of [
    ["model", "Prusa CORE One", ["Studio Core", "Spare"]],
    ["brand", "Prusa", ["Studio Core", "Spare"]],
    ["location", "Private studio", ["Studio Core"]],
  ] as const) {
    choose(page, "Group by", group);
    await shown(within(await page.findByRole("region", { name: label })), ...expected);
  }
  await shown(page, "Bench", "Studio Core", "Spare");
  expect(names(within(page.getByRole("region", { name: "No location" })))).toEqual(["Spare"]);
});

test("search matches the private provider's model across filters and has only one empty result heading", async () => {
  const { page } = await mount([bench], { [`GET ${privateList}`]: saved(snapshot) });
  await shown(page, "Studio Core", "Bench");
  click(page, "Idle: 1");
  await shown(page, "Bench");
  const search = page.getByRole("textbox", { name: "Find a printer" });
  fireEvent.input(search, { target: { value: "  cOrEoNe " } });
  await shown(page, "Studio Core");
  expect(page.getByRole("button", { name: "Idle: 1" })).toHaveProperty("disabled", true);
  fireEvent.input(search, { target: { value: "does not exist" } });
  await page.findByRole("heading", { name: "No matching printers" });
  expect(page.getAllByRole("heading", { level: 2 })).toHaveLength(1);
  expect(names(page)).toEqual([]);
  click(page, "Clear search");
  await shown(page, "Bench");
  expect(pressed(page, "Idle: 1")).toBe("true");
});

test("a group restriction can be cleared while narrowed to one result or no results", async () => {
  const { page } = await mount([bench], { [`GET ${privateList}`]: saved(snapshot) });
  await shown(page, "Studio Core", "Bench");
  choose(page, "Group by", "location");
  await page.findByRole("combobox", { name: "Only show" });
  choose(page, "Only show", "named:Private studio");
  await shown(page, "Studio Core");
  expect(page.queryByRole("combobox", { name: "Group by" })).toBeNull();
  click(page, "Show all groups");
  await shown(page, "Bench", "Studio Core");
  choose(page, "Only show", "named:Private studio");
  click(page, "Idle: 1");
  const clear = await page.findByRole("button", { name: "Show all locations" });
  expect(names(page)).toEqual([]);
  fireEvent.click(clear);
  await shown(page, "Bench");
  expect(pressed(page, "Idle: 1")).toBe("true");
});

test("focus drops the private card, group label and removal prompt while newer access is verified", async () => {
  const { api, page } = await mount([bench], { [`GET ${privateList}`]: saved(snapshot) });
  await shown(page, "Studio Core", "Bench");
  choose(page, "Group by", "location");
  await page.findByRole("combobox", { name: "Only show" });
  choose(page, "Only show", "named:Private studio");
  await shown(page, "Studio Core");
  click(card(page, "Studio Core"), "Actions for Studio Core");
  fireEvent.click(await page.findByRole("button", { name: "Remove printer" }));
  await page.findByRole("alertdialog", { name: "Remove Studio Core?" });

  const older = Promise.withResolvers<ReturnType<typeof saved>>();
  const requested = Promise.withResolvers<void>();
  api.route(`GET ${privateList}`, () => {
    requested.resolve();
    return older.promise;
  });
  window.dispatchEvent(new Event("focus"));
  await requested.promise;
  await page.findByRole("button", { name: "Show all locations" });
  expect(names(page)).toEqual([]);
  expect(page.queryByRole("alertdialog")).toBeNull();
  expect(page.queryByText("Private studio", { exact: false })).toBeNull();
  expect(page.queryByText("Studio account", { exact: false })).toBeNull();
  click(page, "Show all locations");
  await shown(page, "Bench");

  api.route(`GET ${privateList}`, saved({ ...snapshot, name: "Replacement", location: null }));
  document.dispatchEvent(new Event("visibilitychange"));
  await shown(page, "Bench", "Replacement");
  older.resolve(saved(snapshot));
  await settle();
  expect(names(page)).toEqual(["Bench", "Replacement"]);
});

test("a cached restore reads private access afresh and can retry a failed read", async () => {
  const { api, page } = await mount([], { [`GET ${privateList}`]: saved(snapshot) });
  await shown(page, "Studio Core");
  window.dispatchEvent(new Event("pagehide"));
  api.route(`GET ${privateList}`, { status: 503 });
  window.dispatchEvent(Object.assign(new Event("pageshow"), { persisted: false }));
  await settle();
  expect(names(page)).toEqual([]);
  expect(page.queryByRole("alert")).toBeNull();
  window.dispatchEvent(Object.assign(new Event("pageshow"), { persisted: true }));
  const failure = await page.findByRole("alert");
  expect(failure.getAttribute("data-error")).toBe("prusa_list_unavailable");
  expect(names(page)).toEqual([]);
  api.route(`GET ${privateList}`, saved({ ...snapshot, name: "Recovered" }));
  click(within(failure), "Try again");
  await shown(page, "Recovered");
  expect(page.queryByRole("alert")).toBeNull();
});

test("the visible visit checks saved private access with an open fleet stream and stops on disconnect", async () => {
  jest.useFakeTimers();
  const { api, node, page, stream } = await mount([localCore], { [`GET ${privateList}`]: saved(linked) });
  await settle();
  stream.open();
  await settle();
  const hasConnect = { name: "PrusaLink · Prusa Connect not synced yet" };
  expect(card(page, "Atlas").getByRole("button", hasConnect).getAttribute("data-state")).toBe("stale");
  api.route(`GET ${privateList}`, { status: 401 });
  jest.advanceTimersByTime(10_000);
  await settle();
  expect(card(page, "Atlas").queryByRole("button", hasConnect)).toBeNull();
  expect(page.queryByRole("alert")).toBeNull();
  expect(api.sent("POST", poll)).toEqual([]);

  api.route(`GET ${privateList}`, saved(snapshot));
  window.dispatchEvent(new Event("focus"));
  await settle();
  expect(names(page)).toEqual(["Studio Core", "Atlas"]);
  node.remove();
  const reads = api.sent("GET", privateList).length;
  jest.advanceTimersByTime(10_000);
  await settle();
  expect(api.sent("GET", privateList)).toHaveLength(reads);
  expect(api.sent("POST", poll)).toEqual([]);
  expect(stream.opened()).toBe(0);
});

test("provider demand polls one binding for two visible printers and recovers from a transport failure", async () => {
  jest.useFakeTimers();
  const second = { ...snapshot, id: "10000000-0000-4000-8000-000000000006", name: "Studio Spare" };
  const { api, page } = await mount([bench], {
    [`GET ${privateList}`]: saved(snapshot, second),
    [`POST ${poll}`]: () => {
      throw new TypeError("Transport unavailable");
    },
  });
  await settle();
  expect(names(page)).toEqual(["Studio Core", "Studio Spare", "Bench"]);
  jest.advanceTimersByTime(1000);
  await settle();
  expect(api.sent("POST", poll).map(({ body }) => body)).toEqual([binding]);
  expect(page.getByRole("alert").isConnected).toBe(true);
  expect(names(page)).toEqual(["Studio Core", "Studio Spare", "Bench"]);

  api.route(`POST ${poll}`, () => {
    api.route(`GET ${privateList}`, saved({ ...snapshot, state: "IDLE" }, second));
    return { status: 204 };
  });
  jest.advanceTimersByTime(10_000);
  await settle();
  expect(page.queryByRole("alert")).toBeNull();
  click(page, "Printing: 1");
  await settle();
  expect(names(page)).toEqual(["Studio Spare"]);
});

test("a healthy linked printer asks the provider only when its supplement is due", async () => {
  jest.useFakeTimers();
  const { api, page } = await mount([localCore], { [`GET ${privateList}`]: saved(linked) });
  await settle();
  jest.advanceTimersByTime(1000);
  await settle();
  expect(api.sent("POST", poll)).toEqual([]);

  api.route(`GET ${privateList}`, saved({ ...linked, supplement_due: true }));
  api.route(`POST ${poll}`, { status: 204 });
  window.dispatchEvent(new Event("focus"));
  await settle();
  jest.advanceTimersByTime(1000);
  await settle();
  expect(api.sent("POST", poll).map(({ body }) => body)).toEqual([binding]);
  expect(names(page)).toEqual(["Atlas"]);
});

test("a linked cloud fallback stops counting as Printing once its saved reading expires", async () => {
  jest.useFakeTimers({ now: new Date("2026-11-25T18:00:29.500Z") });
  const { page, stream } = await mount([{ ...localCore, status: "unavailable" }], {
    [`GET ${privateList}`]: saved({ ...linked, checked_at: snapshot.checked_at }),
    [`POST ${poll}`]: { status: 204 },
  });
  await settle();
  stream.open();
  await settle();
  click(page, "Printing: 1");
  await settle();
  const progress = card(page, "Atlas").getByRole("progressbar");
  expect(progress.getAttribute("aria-valuenow")).toBe("46");
  // Cross the reading deadline before either kind of poll can run.
  jest.advanceTimersByTime(499);
  await settle();
  expect(names(page)).toEqual(["Atlas"]);
  jest.advanceTimersByTime(1);
  await settle();
  expect(pressed(page, "Printing: 0")).toBe("true");
  expect(names(page)).toEqual([]);
  click(page, "Offline: 1");
  await settle();
  expect(names(page)).toEqual(["Atlas"]);
  expect(card(page, "Atlas").queryByRole("progressbar")).toBeNull();
});

test("a refused provider binding is reverified without retrying that binding", async () => {
  jest.useFakeTimers();
  const recheck = Promise.withResolvers<ReturnType<typeof saved>>();
  const { api, page } = await mount([bench], {
    [`GET ${privateList}`]: saved(snapshot),
    [`POST ${poll}`]: () => {
      api.route(`GET ${privateList}`, () => recheck.promise);
      return { status: 409 };
    },
  });
  await settle();
  expect(names(page)).toEqual(["Studio Core", "Bench"]);
  jest.advanceTimersByTime(1000);
  await settle();
  expect(names(page)).toEqual(["Bench"]);
  expect(page.queryByRole("alert")).toBeNull();
  jest.advanceTimersByTime(10_000);
  await settle();
  expect(api.sent("POST", poll).map(({ body }) => body)).toEqual([binding]);
  recheck.resolve(saved());
  await settle();
  expect(names(page)).toEqual(["Bench"]);
});

test("a provider response completed after page hide does not read, warn or poll again", async () => {
  jest.useFakeTimers();
  const response = Promise.withResolvers<{ status: number }>();
  const { api, page } = await mount([bench], {
    [`GET ${privateList}`]: saved(snapshot),
    [`POST ${poll}`]: () => response.promise,
  });
  await settle();
  jest.advanceTimersByTime(1000);
  await settle();
  expect(api.sent("POST", poll).map(({ body }) => body)).toEqual([binding]);
  window.dispatchEvent(new Event("pagehide"));
  const reads = api.sent("GET", privateList).length;
  response.resolve({ status: 503 });
  await settle();
  expect(page.queryByRole("alert")).toBeNull();
  jest.advanceTimersByTime(10_000);
  await settle();
  expect(api.sent("GET", privateList)).toHaveLength(reads);
  expect(api.sent("POST", poll).map(({ body }) => body)).toEqual([binding]);
});

test("a cached visit resets both disclosures to the saved layout without clearing the filter", async () => {
  const { page, api } = await mount([bench], { [display]: preference("cards") });
  fireEvent.click(await page.findByRole("button", { name: "Hide details, Bench" }));
  const compact = page.getByRole("button", { name: "Compact" });
  fireEvent.click(compact);
  expect(document.activeElement).toBe(compact);
  fireEvent.click(await page.findByRole("button", { name: "Show details, Bench" }));
  click(page, "Idle: 1");
  await page.findByRole("button", { name: "Hide details, Bench" });
  window.dispatchEvent(Object.assign(new Event("pageshow"), { persisted: true }));
  await page.findByRole("button", { name: "Cards", pressed: true });
  expect(pressed(page, "Idle: 1")).toBe("true");
  expect(page.getByRole("button", { name: "Hide details, Bench" }).getAttribute("aria-expanded")).toBe("true");
  fireEvent.click(compact);
  const collapsed = await page.findByRole("button", { name: "Show details, Bench" });
  expect(collapsed.getAttribute("aria-expanded")).toBe("false");
  expect(api.sent("PUT", "/api/printers/display-preference")).toEqual([]);
});

test("working in a card prevents a late Compact default from hiding its details", async () => {
  const loaded = Promise.withResolvers<ReturnType<typeof preference>>();
  const { page } = await mount([bench], { [display]: () => loaded.promise });
  const disclosure = await page.findByRole("button", { name: "Hide details, Bench" });
  disclosure.focus();
  loaded.resolve(preference("compact"));
  await settle();
  expect(pressed(page, "Cards")).toBe("true");
  expect(disclosure.getAttribute("aria-expanded")).toBe("true");
});

test("a session replacement drops the old visit's filter, layout and private card", async () => {
  const { page } = await mount([bench], { [`GET ${privateList}`]: saved(snapshot) });
  await shown(page, "Studio Core", "Bench");
  click(page, "Compact");
  click(page, "Printing: 1");
  await shown(page, "Studio Core");
  setReleaseSession({ epoch: 1, access: { role: "guest" } });
  await shown(page, "Bench");
  expect(pressed(page, "Cards")).toBe("true");
  expect(pressed(page, "All printers: 1")).toBe("true");
});

test("the camera-less private row opens its full card and returns without a manual refresh", async () => {
  const { api, page } = await mount([], { [`GET ${privateList}`]: saved(snapshot) });
  await shown(page, "Studio Core");
  click(page, "Cameras");
  fireEvent.click(await page.findByRole("button", { name: "Show full card, Studio Core" }));
  const back = await page.findByRole("button", { name: "Return to camera, Studio Core" });
  expect(card(page, "Studio Core").getByRole("progressbar").getAttribute("aria-valuenow")).toBe("46");
  fireEvent.click(back);
  await page.findByRole("button", { name: "Show full card, Studio Core" });
  expect(page.queryByRole("button", { name: "Return to camera, Studio Core" })).toBeNull();
  expect(api.sent("POST", `${privateList}/refresh`)).toEqual([]);
});

test("leaving the page releases a light turned on by opening a local camera", async () => {
  const path = `/api/printers/${bench.id}/controls`;
  const controls: { body: unknown; keepalive: boolean | undefined }[] = [];
  const { page } = await mount([{ ...bench, camera: { kind: "mjpeg", shown: "fixture" }, light_on: false }], {
    [`POST ${path}`]: ({ body }, init) => {
      controls.push({ body, keepalive: init?.keepalive });
      return { status: 204 };
    },
  });
  fireEvent.click(await page.findByRole("button", { name: "Camera on Bench", pressed: false }));
  await waitFor(() => expect(controls.map(({ body }) => body)).toEqual([{ control: "light_on" }]));
  window.dispatchEvent(new Event("pagehide"));
  await waitFor(() =>
    expect(controls).toEqual([
      { body: { control: "light_on" }, keepalive: false },
      { body: { control: "light_off" }, keepalive: true },
    ]),
  );
});

test("an automatic light refusal warns without closing the camera or sending light-off", async () => {
  const path = `/api/printers/${bench.id}/controls`;
  const { api, page } = await mount([{ ...bench, camera: { kind: "mjpeg", shown: "fixture" }, light_on: false }], {
    [`POST ${path}`]: { status: 409, body: { error: "unsupported" } },
  });
  fireEvent.click(await page.findByRole("button", { name: "Camera on Bench", pressed: false }));
  await page.findByRole("alert");
  expect(pressed(page, "Camera on Bench")).toBe("true");
  window.dispatchEvent(new Event("pagehide"));
  await settle();
  expect(api.sent("POST", path).map(({ body }) => body)).toEqual([{ control: "light_on" }]);
});

test("saving an already removed printer closes Edit and leaves the other fleet cards visible", async () => {
  const spare = printerFixture({ id: "spare", name: "Spare" });
  const { api, page } = await mount([bench, spare], {}, "printers-workshop");
  await shown(page, "Bench", "Spare");
  click(card(page, "Bench"), "Actions for Bench");
  fireEvent.click(await page.findByRole("button", { name: "Edit printer" }));
  await page.findByRole("heading", { name: "Edit printer" });
  expect(page.getByRole("textbox", { name: "Printer name" })).toHaveProperty("value", "Bench");
  api.route(`POST /api/printers/${bench.id}`, () => {
    api.route(list, { body: [spare] });
    return { status: 404 };
  });
  click(page, "Save changes");
  await shown(page, "Spare");
  expect(page.queryByRole("heading", { name: "Edit printer" })).toBeNull();
  expect((await page.findByRole("alert")).isConnected).toBe(true);
});

test("cancelling the Prusa return opens the fleet with a fresh private read", async () => {
  const { api, page } = await mount([bench], {}, "printers-workshop", ["prusa-return"]);
  await page.findByRole("heading", { name: "Prusa · Prusa Connect" });
  expect(names(page)).toEqual([]);
  api.route(`GET ${privateList}`, saved(snapshot));
  click(page, "Cancel");
  await shown(page, "Studio Core", "Bench");
  expect(page.queryByRole("heading", { name: "Prusa · Prusa Connect" })).toBeNull();
});
