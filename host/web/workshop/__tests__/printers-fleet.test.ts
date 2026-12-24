import { afterEach, expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { printerFixture } from "../../../../apps/printers/web/src/fleet-data/__tests__/printer-fixture";
import { placePublished, setReleaseSession } from "../../src/release/document";
import { fakeApi } from "./fake-api";

const a = printerFixture({ id: "atlas", name: "Atlas", location: "Bench", bed_temp: 62 });
const b = printerFixture({ id: "bench", name: "Bench", location: "Studio", job_state: "printing", job_progress: 0.41 });
const c = printerFixture({ id: "core", name: "Core", location: "Bench", status: "unavailable" });
const mounted: HTMLElement[] = [];
afterEach(() => {
  for (const node of mounted.splice(0)) node.remove();
});

const fleetRoute = "GET /api/printers";
const display = "GET /api/printers/display-preference";
const camera = "GET /api/printers/camera-preferences";
const displayBody = (layout: string) => ({ default_view: layout, profile_scope: "fixture" });

async function mount(routes: Parameters<typeof fakeApi>[0] = {}, tag = "printers-fleet") {
  const api = fakeApi({ [fleetRoute]: { body: [a, b, c] }, "GET /api/printer-models": { body: [a.model] }, ...routes });
  const stream = api.stream("/api/printers/events");
  const node = await placePublished("printers", tag);
  mounted.push(node);
  document.body.append(node);
  const page = within(node);
  return { api, node, page, stream };
}

const names = (page: ReturnType<typeof within>) =>
  page.queryAllByRole("article").map((card: HTMLElement) => card.getAttribute("aria-label"));

test("filters and group restrictions return after a whole-fleet search is cleared", async () => {
  const { page } = await mount();
  await page.findByRole("article", { name: "Atlas" });
  expect(names(page)).toEqual(["Bench", "Atlas", "Core"]);
  fireEvent.click(page.getByRole("checkbox", { name: "Hide offline" }));
  await waitFor(() => expect(names(page)).toEqual(["Bench", "Atlas"]));
  const groups = page.getByRole<HTMLSelectElement>("combobox", { name: "Group by" });
  fireEvent.change(groups, { target: { value: "location" } });
  const only = await page.findByRole<HTMLSelectElement>("combobox", { name: "Only show" });
  fireEvent.change(only, { target: { value: "named:Bench" } });
  await waitFor(() => expect(names(page)).toEqual(["Atlas"]));
  const search = page.getByRole("textbox", { name: "Find a printer" });
  fireEvent.input(search, { target: { value: "Core" } });
  await waitFor(() => expect(names(page)).toEqual(["Core"]));
  expect(page.getByRole<HTMLButtonElement>("button", { name: "Offline: 1" }).disabled).toBe(true);
  fireEvent.click(page.getByRole("button", { name: "Clear search" }));
  await waitFor(() => expect(names(page)).toEqual(["Atlas"]));
  expect(document.activeElement).toBe(search);
});

test("independent Cards and Compact disclosures survive switching layout and the Add form", async () => {
  const { api, page } = await mount({ [display]: { body: displayBody("compact") } }, "printers-workshop");
  const show = () => page.findByRole("button", { name: "Show details, Atlas" });
  const hide = () => page.findByRole("button", { name: "Hide details, Atlas" });
  fireEvent.click(await show());
  await hide();
  fireEvent.click(page.getByRole("button", { name: "Cards" }));
  fireEvent.click(await hide());
  await show();
  fireEvent.click(page.getByRole("button", { name: "Compact" }));
  await hide();
  fireEvent.click(page.getByRole("button", { name: "Add printer" }));
  await page.findByRole("heading", { name: "Add printer" });
  fireEvent.click(page.getByRole("button", { name: "Cancel" }));
  await hide();
  fireEvent.click(page.getByRole("button", { name: "Cards" }));
  await show();
  expect(api.sent("PUT", "/api/printers/display-preference")).toEqual([]);
});

test("a fleet outage keeps the last card until a real SSE reset recovers it", async () => {
  const { api, page, stream } = await mount();
  await page.findByRole("article", { name: "Atlas" });
  expect(stream.opened()).toBe(1);
  api.route(fleetRoute, { status: 503 });
  stream.send("reset", {});
  await page.findByRole("alert");
  expect(page.getByRole("article", { name: "Atlas" }).isConnected).toBe(true);
  api.route(fleetRoute, { body: [b] });
  stream.send("reset", {});
  await waitFor(() => expect(names(page)).toEqual(["Bench"]));
  expect(page.queryByRole("alert")).toBeNull();
});

test("camera preference failure can recover and hide rows without cameras without changing totals", async () => {
  const { api, page } = await mount({ [camera]: { status: 503 } });
  await page.findByRole("article", { name: "Atlas" });
  fireEvent.click(page.getByRole("button", { name: "Cameras" }));
  const warning = within(await page.findByRole("alert"));
  api.route(camera, {
    body: {
      profile_scope: "fixture",
      live_feeds: "paused",
      max_live_feeds: 2,
      max_fps: 5,
      snapshot_interval_seconds: 10,
      show_without_camera: false,
    },
  });
  fireEvent.click(warning.getByRole("button", { name: "Try again" }));
  await waitFor(() => expect(names(page)).toEqual([]));
  expect(page.getByRole("button", { name: "All printers: 3" }).getAttribute("aria-pressed")).toBe("true");
});

test("a guest gets Cards and no personal requests or Add action", async () => {
  setReleaseSession({ epoch: 5, access: { role: "guest" } });
  const { api, page } = await mount({ [display]: { status: 401 } });
  await page.findByRole("article", { name: "Atlas" });
  expect(page.getByRole("button", { name: "Cards" }).getAttribute("aria-pressed")).toBe("true");
  expect(page.queryByRole("button", { name: "Add printer" })).toBeNull();
  expect(api.sent("GET", "/api/printers/prusa-connect")).toEqual([]);
});
