import { afterEach, expect, test } from "bun:test";
import { fireEvent, waitFor, waitForElementToBeRemoved, within } from "@testing-library/dom";
import { Masonry } from "../../../../apps/printers/web/src/elements/fleet/masonry";
import { printerFixture } from "../../../../apps/printers/web/src/fleet-data/__tests__/printer-fixture";
import { placePublished, setReleaseSession } from "../../src/release/document";
import { fakeApi } from "./fake-api";

const atlas = printerFixture({ camera: { kind: "mjpeg", shown: "http://printer.invalid/camera" }, light_on: false });
const lab = printerFixture({ id: "lab", name: "Lab", camera: atlas.camera });
const core = printerFixture({ id: "core", name: "Core One" });
const fleet = "GET /api/printers";
const camera = "GET /api/printers/camera-preferences";
const prusa = "GET /api/printers/prusa-connect";
const controls = "/api/printers/atlas/controls";
const preferences = {
  profile_scope: "fixture",
  live_feeds: "paused",
  max_live_feeds: 1,
  max_fps: 5,
  snapshot_interval_seconds: 10,
  show_without_camera: true,
};

function viewport(width: number) {
  const dom: unknown = Reflect.get(window, "happyDOM");
  if (!dom || typeof dom !== "object" || !("setViewport" in dom) || typeof dom.setViewport !== "function")
    throw new Error("Expected Happy DOM viewport controls");
  dom.setViewport({ width });
}

const mounted = new Set<HTMLElement>();
const originalWidth = window.innerWidth;
afterEach(() => {
  for (const node of mounted) node.remove();
  mounted.clear();
  viewport(originalWidth);
});

async function mount(routes: Parameters<typeof fakeApi>[0] = {}) {
  viewport(1200);
  const api = fakeApi({
    [fleet]: { body: [atlas] },
    "GET /api/printer-models": { body: [atlas.model] },
    ...routes,
  });
  const stream = api.stream("/api/printers/events");
  const node = await placePublished("printers", "printers-fleet");
  mounted.add(node);
  document.body.append(node);
  stream.open();
  return { api, node, page: within(node), stream };
}

function cameraOn(page: ReturnType<typeof within>, pressed: boolean) {
  return page.findByRole("button", { name: "Camera on Atlas", pressed });
}

function live(page: ReturnType<typeof within>) {
  return page.findByRole("img", { name: "Live camera" });
}

function feedUrl(image: HTMLElement) {
  return new URL(image.getAttribute("src") ?? "", document.baseURI);
}

async function expectFocus(control: HTMLElement) {
  await waitFor(() => expect(document.activeElement === control).toBe(true));
}

async function select(page: ReturnType<typeof within>, name: "Cards" | "Compact" | "Cameras") {
  fireEvent.click(await page.findByRole("button", { name }));
  await page.findByRole("button", { name, pressed: true });
}

test("the original camera toggle opens and stops the relay in Cards and Compact, not the paused Cameras tile", async () => {
  const { page } = await mount({ [camera]: { body: preferences } });
  fireEvent.click(await cameraOn(page, false));
  const first = await live(page);
  expect(feedUrl(first).searchParams.get("fps")).toBe("5");
  await select(page, "Compact");
  await live(page);
  fireEvent.click(await cameraOn(page, true));
  await cameraOn(page, false);
  expect(first.hasAttribute("src")).toBe(false);
  expect(page.queryByRole("img", { name: "Live camera" })).toBeNull();
  await select(page, "Cameras");
  await page.findByRole("button", { name: "Play camera, Atlas" });
  await select(page, "Cards");
  await cameraOn(page, false);
});

test("the full-card camera toggle starts a configured paused feed, then stops and restarts it", async () => {
  const { page } = await mount({ [camera]: { body: preferences } });
  await select(page, "Cameras");
  fireEvent.click(await page.findByRole("button", { name: "Show full card, Atlas" }));
  const back = await page.findByRole("button", { name: "Return to camera, Atlas" });
  await expectFocus(back);
  fireEvent.click(await cameraOn(page, false));
  const first = await live(page);
  fireEvent.click(await cameraOn(page, true));
  await cameraOn(page, false);
  expect(first.hasAttribute("src")).toBe(false);
  fireEvent.click(await cameraOn(page, false));
  expect(await live(page)).not.toBe(first);
  fireEvent.click(back);
  await expectFocus(await page.findByRole("button", { name: "Show full card, Atlas" }));
});

test.each(["tile", "full card"] as const)("Play focuses the next camera control in a %s", async (view) => {
  const { page } = await mount({ [camera]: { body: preferences } });
  await select(page, "Cameras");
  if (view === "full card") {
    fireEvent.click(await page.findByRole("button", { name: "Show full card, Atlas" }));
    await expectFocus(await page.findByRole("button", { name: "Return to camera, Atlas" }));
  }
  const play = await page.findByRole("button", { name: "Play camera, Atlas" });
  const next = page.getByRole("button", {
    name: view === "tile" ? "Show full card, Atlas" : "Return to camera, Atlas",
  });
  play.focus();
  fireEvent.click(play);
  await live(page);
  await expectFocus(next);
});

test("floating focuses Close when the published viewer opens, then docking returns focus to the source", async () => {
  const { page } = await mount({ [camera]: { body: preferences } });
  await select(page, "Cameras");
  const float = await page.findByRole<HTMLButtonElement>("button", { name: "Float camera, Atlas" });
  await waitFor(() => expect(float.disabled).toBe(false));
  float.focus();
  fireEvent.click(float);
  const viewer = within(await page.findByRole("region", { name: "Atlas camera" }));
  const close = viewer.getByRole("button", { name: "Close" });
  await expectFocus(close);
  fireEvent.click(close);
  await expectFocus(await page.findByRole("button", { name: "Float camera, Atlas" }));
  expect(page.queryByRole("region", { name: "Atlas camera" })).toBeNull();
});

test("a floating viewer can switch printers and restores focus to the toolbar if its source card is filtered out", async () => {
  const { page } = await mount({ [fleet]: { body: [atlas, lab] }, [camera]: { body: preferences } });
  await select(page, "Cameras");
  fireEvent.click(await page.findByRole("button", { name: "Float camera, Atlas" }));
  const viewer = within(await page.findByRole("region", { name: "Atlas camera" }));
  const first = await live(viewer);
  fireEvent.click(await page.findByRole("button", { name: "Float camera, Lab" }));
  const next = within(await page.findByRole("region", { name: "Lab camera" }));
  expect(feedUrl(await live(next)).pathname).toBe("/api/printers/lab/camera/mjpeg");
  expect(first.hasAttribute("src")).toBe(false);
  fireEvent.input(page.getByRole("textbox", { name: "Find a printer" }), { target: { value: "Atlas" } });
  await waitFor(() => expect(page.queryAllByRole("article", { name: "Lab" })).toHaveLength(0));
  const close = next.getByRole("button", { name: "Close" });
  close.focus();
  fireEvent.click(close);
  await expectFocus(page.getByRole("button", { name: "Cameras" }));
  expect(page.queryByRole("region", { name: "Lab camera" })).toBeNull();
});

test("crossing into the phone viewport docks Camera feeds and collapse/reopen moves focus within the tile", async () => {
  const { page } = await mount({ [camera]: { body: preferences } });
  await select(page, "Cameras");
  fireEvent.click(await page.findByRole("button", { name: "Float camera, Atlas" }));
  const original = await live(within(await page.findByRole("region", { name: "Atlas camera" })));
  viewport(390);
  await page.findByRole("button", { name: "Full screen, Atlas" });
  expect(await live(page)).not.toBe(original);
  expect(original.hasAttribute("src")).toBe(false);
  expect(page.queryByRole("button", { name: "Float camera, Atlas" })).toBeNull();
  fireEvent.click(page.getByRole("button", { name: "Collapse camera, Atlas" }));
  const reopen = await page.findByRole("button", { name: "Open camera, Atlas" });
  await expectFocus(reopen);
  expect(page.queryByRole("img", { name: "Live camera" })).toBeNull();
  fireEvent.click(reopen);
  await expectFocus(await page.findByRole("button", { name: "Collapse camera, Atlas" }));
  await live(page);
  viewport(1200);
  await page.findByRole("button", { name: "Float camera, Atlas" });
  expect(page.queryByRole("region", { name: "Atlas camera" })).toBeNull();
});

test("fleet disconnect releases the old relay and reconnects the open camera", async () => {
  const { node, page } = await mount();
  fireEvent.click(await cameraOn(page, false));
  const original = await live(page);
  node.remove();
  expect(original.hasAttribute("src")).toBe(false);
  document.body.append(node);
  expect(await live(page)).not.toBe(original);
  await cameraOn(page, true);
});

test("an offline camera releases its relay and a fresh reading restarts the feed", async () => {
  const { page, stream } = await mount({ [camera]: { body: { ...preferences, live_feeds: "all" } } });
  await select(page, "Cameras");
  const first = await live(page);
  stream.send("printer", { ...atlas, status: "unavailable" });
  const tile = within(await page.findByRole("article", { name: "Atlas" }));
  await waitFor(() => expect(tile.getByRole("status").getAttribute("data-state")).toBe("offline"));
  expect(first.hasAttribute("src")).toBe(false);
  stream.send("printer", atlas);
  expect(await live(tile)).not.toBe(first);
});

test("closing and reopening a card camera waits for the preceding automatic light-off", async () => {
  const switchingOff = Promise.withResolvers<{ status: number }>();
  const { api, page } = await mount();
  api.route(`POST ${controls}`, ({ body }) =>
    body && typeof body === "object" && "control" in body && body.control === "light_off"
      ? switchingOff.promise
      : { status: 204 },
  );
  const commands = () => api.sent("POST", controls).map(({ body }) => body);
  fireEvent.click(await cameraOn(page, false));
  await waitFor(() => expect(commands()).toEqual([{ control: "light_on" }]));
  fireEvent.click(await cameraOn(page, true));
  await waitFor(() => expect(commands()).toEqual([{ control: "light_on" }, { control: "light_off" }]));
  fireEvent.click(await cameraOn(page, false));
  await live(page);
  expect(commands()).toEqual([{ control: "light_on" }, { control: "light_off" }]);
  switchingOff.resolve({ status: 204 });
  await waitFor(() =>
    expect(commands()).toEqual([{ control: "light_on" }, { control: "light_off" }, { control: "light_on" }]),
  );
});

test("closing a camera does not send automatic light-off after the member loses control of that printer", async () => {
  setReleaseSession({ epoch: 1, access: { role: "member", profile: "fixture", version: 0, printer_ids: [atlas.id] } });
  const { api, page, stream } = await mount();
  const litAtlas = { ...atlas, light_on: true };
  api.route(`POST ${controls}`, ({ body }) => {
    if (body && typeof body === "object" && "control" in body && body.control === "light_on")
      api.route(fleet, { body: [litAtlas] });
    return { status: 204 };
  });
  fireEvent.click(await cameraOn(page, false));
  const image = await live(page);
  const cameraRegion = page.getByRole("region", { name: "Atlas camera" });
  const region = within(cameraRegion);
  await region.findByRole("button", { name: "Light", pressed: true });
  const lightRemoved = waitForElementToBeRemoved(() => region.queryAllByRole("button", { name: "Light" }), {
    container: cameraRegion,
  });
  const printing = { ...litAtlas, job_state: "printing" };
  api.route(fleet, { body: [printing] });
  stream.send("printer", printing);
  await page.findByRole("button", { name: "Printing: 1" });
  await lightRemoved;
  fireEvent.click(await cameraOn(page, true));
  await cameraOn(page, false);
  expect(image.hasAttribute("src")).toBe(false);
  expect(api.sent("POST", controls).map(({ body }) => body)).toEqual([{ control: "light_on" }]);
});

test("a guest can open a mounted printer's camera after access changes without operating its light", async () => {
  const { api, node, page } = await mount({ [camera]: { body: preferences } });
  await cameraOn(page, false);
  // Observe removal without having Bun format the still-mounted button on each retry.
  const addRemoved = waitForElementToBeRemoved(() => page.queryAllByRole("button", { name: "Add printer" }), {
    container: node,
  });
  setReleaseSession({ epoch: 2, access: { role: "guest" } });
  await addRemoved;
  fireEvent.click(await cameraOn(page, false));
  await live(page);
  expect(node.isConnected).toBe(true);
  expect(api.sent("POST", controls)).toEqual([]);
});

test("a refused automatic light-on raises an alert without preventing the camera from opening", async () => {
  const { api, page } = await mount({ [`POST ${controls}`]: { status: 503 } });
  fireEvent.click(await cameraOn(page, false));
  expect((await page.findByRole("alert")).isConnected).toBe(true);
  await live(page);
  fireEvent.click(await cameraOn(page, true));
  await cameraOn(page, false);
  expect(api.sent("POST", controls).map(({ body }) => body)).toEqual([{ control: "light_on" }]);
});

test("restoring a cached visit retains filters but clears the temporary camera and layout choices", async () => {
  const { page } = await mount({ [fleet]: { body: [atlas, lab] }, [camera]: { body: preferences } });
  await select(page, "Cameras");
  const search = page.getByRole("textbox", { name: "Find a printer" });
  fireEvent.input(search, { target: { value: "Atlas" } });
  fireEvent.click(await page.findByRole("button", { name: "Play camera, Atlas" }));
  await live(page);
  // Happy DOM aliases PageTransitionEvent to Event, so supply the browser notification's missing field.
  window.dispatchEvent(Object.assign(new PageTransitionEvent("pagehide"), { persisted: true }));
  window.dispatchEvent(Object.assign(new PageTransitionEvent("pageshow"), { persisted: true }));
  await page.findByRole("button", { name: "Cards", pressed: true });
  expect(search).toHaveProperty("value", "Atlas");
  expect(page.queryByRole("article", { name: "Lab" })).toBeNull();
  await select(page, "Cameras");
  await page.findByRole("button", { name: "Play camera, Atlas" });
  expect(page.queryByRole("img", { name: "Live camera" })).toBeNull();
});

test("the private Prusa list alert can be retried without losing the existing printer", async () => {
  const { api, page } = await mount({ [prusa]: { status: 503 } });
  const warning = await page.findByRole("alert");
  expect(warning.getAttribute("data-error")).toBe("prusa_list_unavailable");
  api.route(prusa, { body: { printers: [] } });
  fireEvent.click(within(warning).getByRole("button", { name: "Try again" }));
  await waitFor(() => expect(page.queryAllByRole("alert")).toHaveLength(0));
  await page.findByRole("article", { name: "Atlas" });
});

test("masonry assigns grid slots to late printer publications and repacks when the first printer is removed", async () => {
  const { page, stream } = await mount({ [fleet]: { body: [atlas, core] } });
  const first = await page.findByRole("article", { name: "Atlas" });
  const firstCard = first.closest("printers-card");
  const grid = firstCard?.parentElement;
  if (!grid) throw new Error("Expected the printer's layout container");
  grid.style.setProperty("--columns", "2");
  grid.style.columnGap = "12px";
  stream.send("printer", lab);
  const labCard = (await page.findByRole("article", { name: "Lab" })).closest("printers-card");
  if (!(labCard instanceof HTMLElement)) throw new Error("Expected a published Lab card");
  await waitFor(() => expect(labCard.style.gridRow).toBe("13 / span 1"));
  expect(grid.hasAttribute("data-packed")).toBe(true);
  stream.send("removed", { id: atlas.id });
  await waitFor(() => expect(labCard.style.gridRow).toBe("1 / span 1"));
  expect(labCard.style.gridColumn).toBe("2");
  expect(page.queryByRole("article", { name: "Atlas" })).toBeNull();
});

test("a resized camera moves the next tile to the shorter column; a one-column viewport clears packing", () => {
  const host = document.createElement("div");
  const grid = document.createElement("section");
  grid.className = "printers-fleet-camera-grid";
  grid.style.setProperty("--columns", "2");
  grid.style.columnGap = "12px";
  const first = document.createElement("article");
  const second = document.createElement("article");
  const third = document.createElement("article");
  // Happy DOM does not lay out documents. Supply the heights the viewport would measure.
  let firstHeight = 18;
  Object.defineProperty(first, "offsetHeight", { get: () => firstHeight });
  Object.defineProperty(second, "offsetHeight", { value: 42 });
  Object.defineProperty(third, "offsetHeight", { value: 11 });
  grid.append(first, second, third);
  host.append(grid);
  mounted.add(host);
  document.body.append(host);

  let resize: (target: Element) => void = () => {
    throw new Error("Expected Masonry to register a resize callback");
  };
  const masonry = new Masonry((changed) => {
    const watched = new Set<Element>();
    resize = (target) => {
      if (watched.has(target)) changed([{ target }]);
    };
    return {
      observe: (target) => void watched.add(target),
      unobserve: (target) => void watched.delete(target),
      disconnect: () => watched.clear(),
    };
  });
  try {
    masonry.use(host);
    expect([third.style.gridColumn, third.style.gridRow]).toEqual(["1", "31 / span 11"]);

    firstHeight = 60;
    resize(first);
    expect([third.style.gridColumn, third.style.gridRow]).toEqual(["2", "55 / span 11"]);

    grid.style.setProperty("--columns", "1");
    resize(grid);
    expect(grid.hasAttribute("data-packed")).toBe(false);
    expect([third.style.gridColumn, third.style.gridRow]).toEqual(["", ""]);
  } finally {
    masonry.disconnect();
  }
});
