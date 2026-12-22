import { expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import type { GlobalWindow } from "happy-dom";
import { act, fireEvent, render, screen, waitFor, within } from "../../__tests__/as-admin";
import { nth } from "../../__tests__/items";
import { WorkshopScreen } from "../screen";
import { printer } from "./fixtures";
import { workshop } from "./workshop-api";

const camera = { kind: "mjpeg", shown: "http://printer.example/camera" } as const;
const atlas = printer({ id: "1", name: "Atlas", camera, bed_temp: 52, light_on: false });
const lab = printer({ id: "2", name: "Lab", camera, bed_temp: 60, light_on: true });
const core = printer({ id: "3", name: "Core", camera: null, bed_temp: 40 });
const preferencesPath = "/api/printers/camera-preferences";
const profile = "67156da3-620e-499c-889b-8359d95ddd16";
const preferences = {
  profile_scope: profile,
  live_feeds: "all",
  max_live_feeds: 2,
  snapshot_interval_seconds: 10,
  show_without_camera: true,
};

function openFleet(overrides: Record<string, unknown> = {}, printers = [atlas, lab, core]) {
  const api = workshop(printers);
  const stream = api.stream("/api/printers/events");
  api.route(`GET ${preferencesPath}`, { body: { ...preferences, ...overrides } });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  return { api, stream, user };
}

function tile(name: string) {
  const article = screen
    .getAllByRole("heading", { name })
    .find((heading) => heading.closest("article"))
    ?.closest("article");
  if (!article) throw new Error(`${name} is not in the fleet`);
  return within(article);
}

test("the same per-feed limit follows cards, compact, tiles and the floating camera, not snapshots", async () => {
  const { api, user } = openFleet({ max_fps: 2, live_feeds: "limited", max_live_feeds: 1 });
  api.route("GET /api/printers/2/camera/snapshot", { body: "frame" });
  const capped = async () => {
    const image = await screen.findByRole("img", { name: "Live camera" });
    expect(image.getAttribute("src")).toBe("/api/printers/1/camera/mjpeg?fps=2");
  };
  await user.click(await screen.findByRole("button", { name: "Camera on Atlas" }));
  await capped();
  await user.click(screen.getByRole("button", { name: "Compact" }));
  await capped();
  await user.click(screen.getByRole("button", { name: "Cameras" }));
  await capped();
  await screen.findByRole("img", { name: "Snapshot from Lab" });
  expect(nth(api.sent("GET", "/api/printers/2/camera/snapshot"), 0).query).toBe("");
  await user.click(tile("Atlas").getByRole("button", { name: "Float camera, Atlas" }));
  await capped();
  await user.click(screen.getByRole("button", { name: "Close" }));
  await capped();
});

test("a camera, row and full card can replace one another without operating a printer", async () => {
  const { api, user } = openFleet();
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  await screen.findAllByRole("img", { name: "Live camera" });
  const image = tile("Atlas").getByRole("img", { name: "Live camera" });
  await user.click(tile("Atlas").getByRole("button", { name: "Collapse camera, Atlas" }));
  expect(image.getAttribute("src")).toBeNull();
  expect(tile("Lab").getByRole("img", { name: "Live camera" })).toBeTruthy();
  const reopen = tile("Atlas").getByRole("button", { name: "Open camera, Atlas" });
  expect(document.activeElement).toBe(reopen);
  await user.click(reopen);
  await user.click(tile("Atlas").getByRole("button", { name: "Show full card, Atlas" }));
  expect(tile("Atlas").getByRole("heading", { name: "Temperatures" })).toBeTruthy();
  expect(tile("Atlas").getByRole("img", { name: "Live camera" })).toBeTruthy();
  await user.click(tile("Atlas").getByRole("button", { name: "Return to camera, Atlas" }));
  expect(tile("Atlas").queryByRole("heading", { name: "Temperatures" })).toBeNull();
  expect(api.sent("POST", "/api/printers/1/controls")).toHaveLength(0);
  expect(api.sent("PUT", preferencesPath)).toHaveLength(0);
});

test("paused tiles wait for play, and a play choice survives a search and layout switch", async () => {
  const { user } = openFleet({ live_feeds: "paused" });
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  const play = await screen.findByRole("button", { name: "Play camera, Lab" });
  expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
  await user.click(play);
  expect(tile("Lab").getByRole("img", { name: "Live camera" })).toBeTruthy();
  expect(tile("Atlas").getByRole("button", { name: "Play camera, Atlas" })).toBeTruthy();
  const search = screen.getByRole("textbox", { name: "Find a printer" });
  await user.type(search, "Atlas");
  expect(screen.queryByRole("heading", { name: "Lab" })).toBeNull();
  await user.click(screen.getByRole("button", { name: "Cards" }));
  await user.clear(search);
  await user.click(screen.getByRole("button", { name: "Cameras" }));
  expect(tile("Lab").getByRole("img", { name: "Live camera" })).toBeTruthy();
});

test("a printer without a camera opens its normal card from the No camera row", async () => {
  const { user } = openFleet();
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  expect(tile("Core").getByText("No camera")).toBeTruthy();
  await user.click(tile("Core").getByRole("button", { name: "Show full card, Core" }));
  expect(tile("Core").getByRole("heading", { name: "Temperatures" })).toBeTruthy();
  await user.click(tile("Core").getByRole("button", { name: "Return to camera, Core" }));
  expect(tile("Core").getByText("No camera")).toBeTruthy();
});

test("hiding no-camera printers changes the Cameras count but not the fleet filters", async () => {
  const { user } = openFleet({ show_without_camera: false });
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  await screen.findByRole("heading", { name: "2 of 3 printers · 1 without a camera hidden" });
  expect(screen.queryByRole("heading", { name: "Core" })).toBeNull();
  expect(screen.getByRole("button", { name: "All printers: 3" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Compact" }));
  expect(screen.getByRole("heading", { name: "Core" })).toBeTruthy();
});

test("a JPEG feed stays labelled as snapshots in a tile and floating window, without bypassing playback limits", async () => {
  const jpeg = { ...lab, camera: { kind: "snapshot", shown: "https://camera.example" } } as const;
  const { api, user } = openFleet({ live_feeds: "limited", max_live_feeds: 1 }, [atlas, jpeg]);
  api.route("GET /api/printers/2/camera/snapshot", { body: "frame" });
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  await screen.findByRole("img", { name: "Snapshot from Lab" });
  expect(tile("Lab").queryByRole("img", { name: "Camera snapshots" })).toBeNull();
  await user.click(tile("Atlas").getByRole("button", { name: "Collapse camera, Atlas" }));
  const image = tile("Lab").getByRole("img", { name: "Camera snapshots" });
  fireEvent.load(image);
  expect(tile("Lab").getByText("Snapshots · ~1 s")).toBeTruthy();
  await user.click(tile("Lab").getByRole("button", { name: "Float camera, Lab" }));
  expect(image.getAttribute("src")).toBeNull();
  const viewer = within(screen.getByRole("region", { name: "Lab camera" }));
  fireEvent.load(viewer.getByRole("img", { name: "Camera snapshots" }));
  expect(viewer.getByText("Snapshots · ~1 s")).toBeTruthy();
  expect(viewer.getByRole("button", { name: "Full screen" })).toBeTruthy();
  expect(viewer.queryByText("Live")).toBeNull();
});

test("limited playback grants the next tile a live feed when the first collapses", async () => {
  const { api, user } = openFleet({ live_feeds: "limited", max_live_feeds: 1 });
  const photo = "/api/printers/2/camera/snapshot";
  api.route(`GET ${photo}`, { body: "frame" });
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  await screen.findByRole("img", { name: "Snapshot from Lab" });
  expect(tile("Lab").getByText("Snapshot · 0 s ago")).toBeTruthy();
  expect(tile("Atlas").getByRole("img", { name: "Live camera" })).toBeTruthy();
  expect(tile("Lab").queryByRole("img", { name: "Live camera" })).toBeNull();
  await user.click(tile("Atlas").getByRole("button", { name: "Collapse camera, Atlas" }));
  expect(tile("Lab").getByRole("img", { name: "Live camera" })).toBeTruthy();
});

test("limited playback discards the previous still as soon as its source changes", async () => {
  const { api, user, stream } = openFleet({ live_feeds: "limited", max_live_feeds: 1 });
  const photo = "/api/printers/2/camera/snapshot";
  api.route(`GET ${photo}`, { body: "frame" });
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  const image = await screen.findByRole("img", { name: "Snapshot from Lab" });
  api.route(`GET ${photo}`, { status: 502 });
  act(() => stream.send("printer", { ...lab, camera: { ...camera, still_revision: "replacement" } }));
  await screen.findByText("Snapshot unavailable");
  expect(image.isConnected).toBe(false);
  expect(api.sent("GET", photo)).toHaveLength(2);
});

test("a failed snapshot explains that it is unavailable without opening another live feed", async () => {
  const { user } = openFleet({ live_feeds: "limited", max_live_feeds: 1 });
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  await screen.findByText("Snapshot unavailable");
  expect(tile("Lab").queryByRole("img", { name: "Live camera" })).toBeNull();
});

test("a snapshot identifies a certificate failure without falling back to a live feed", async () => {
  const { api, user } = openFleet({ live_feeds: "limited", max_live_feeds: 1 });
  api.route("GET /api/printers/2/camera/snapshot", { status: 502, body: { error: "certificate" } });
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  expect(await tile("Lab").findByText(/Check the printer's address and serial/)).toBeTruthy();
  expect(tile("Lab").queryByRole("img")).toBeNull();
});

test("a new visit can open directly in Cameras without writing that preference", async () => {
  const api = workshop([atlas]);
  api.route("GET /api/printers/display-preference", {
    body: { profile_scope: profile, default_view: "cameras" },
  });
  render(<WorkshopScreen />);
  await screen.findByRole("img", { name: "Live camera" });
  expect(screen.getByRole("button", { name: "Cameras" }).getAttribute("aria-pressed")).toBe("true");
  expect(api.sent("PUT", "/api/printers/display-preference")).toHaveLength(0);
});

test.each(["Cards", "Compact"])("%s waits for settings, then allows Original playback on failure", async (layout) => {
  const pending = Promise.withResolvers<{ status: number }>();
  const { api, user } = openFleet();
  api.route(`GET ${preferencesPath}`, () => pending.promise);
  await user.click(await screen.findByRole("button", { name: layout }));
  await user.click(await screen.findByRole("button", { name: "Camera on Lab" }));
  expect(screen.getByText("Waiting for camera settings…")).toBeTruthy();
  expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();

  pending.resolve({ status: 503 });
  const retry = await screen.findByRole("button", { name: "Try again" });
  const original = "/api/printers/2/camera/mjpeg";
  const liveSource = () => screen.getByRole("img", { name: "Live camera" }).getAttribute("src");
  expect(liveSource()).toBe(original);
  expect(screen.getByText(/Original frame rate/)).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Float the camera" }));
  expect(liveSource()).toBe(original);

  api.route(`GET ${preferencesPath}`, { body: { ...preferences, max_fps: 2 } });
  await user.click(retry);
  await waitFor(() => expect(liveSource()).toBe(`${original}?fps=2`));
  expect(screen.queryByText(/Original frame rate/)).toBeNull();
});

test("a failed refresh retains the known frame rate for manually opened feeds", async () => {
  const { api, user } = openFleet({ max_fps: 5 });
  await user.click(await screen.findByRole("button", { name: "Camera on Lab" }));
  const image = await screen.findByRole("img", { name: "Live camera" });
  api.route(`GET ${preferencesPath}`, { status: 503 });
  act(() => window.dispatchEvent(new Event("focus")));
  await screen.findByRole("button", { name: "Try again" });
  expect(screen.getByText(/Could not read the Cameras settings.*5 fps/)).toBeTruthy();
  expect(image.getAttribute("src")).toBe("/api/printers/2/camera/mjpeg?fps=5");
});

test("a failed settings read never opens all cameras as a fallback", async () => {
  const { api, user } = openFleet();
  api.route(`GET ${preferencesPath}`, { status: 503 });
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  const retry = await screen.findByRole("button", { name: "Try again" });
  expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
  api.route(`GET ${preferencesPath}`, { status: 401 });
  await user.click(retry);
  await screen.findAllByRole("img", { name: "Live camera" });
});

test("restoring a visit clears Cameras playback and disclosure choices", async () => {
  const { user } = openFleet({ live_feeds: "paused" });
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  await user.click(await screen.findByRole("button", { name: "Play camera, Atlas" }));
  await user.click(tile("Atlas").getByRole("button", { name: "Collapse camera, Atlas" }));
  await user.click(tile("Lab").getByRole("button", { name: "Show full card, Lab" }));

  await act(async () => window.dispatchEvent(Object.assign(new Event("pageshow"), { persisted: true })));
  await user.click(screen.getByRole("button", { name: "Cameras" }));
  await screen.findByRole("button", { name: "Play camera, Atlas" });
  expect(tile("Lab").queryByRole("heading", { name: "Temperatures" })).toBeNull();
  expect(tile("Lab").getByRole("button", { name: "Play camera, Lab" })).toBeTruthy();
});

test("a collapsed row keeps its notices and opens the full card from the notice pill", async () => {
  const { user } = openFleet({}, [
    {
      ...atlas,
      errors: [
        {
          message: "temperature.check",
          category: "temperature",
          level: "check",
          place: "printer",
          title: "Check bed",
          detail: "Check the bed.",
        },
      ],
    },
    lab,
    core,
  ]);
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  await user.click(tile("Atlas").getByRole("button", { name: "Collapse camera, Atlas" }));
  await user.click(tile("Atlas").getByRole("button", { name: "1 notice, Atlas" }));
  expect(tile("Atlas").getByRole("heading", { name: "Temperatures" })).toBeTruthy();
});

test("returning a paused tile from the floating window restores its feed and focus", async () => {
  const { api, user } = openFleet({ live_feeds: "paused" });
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  await screen.findByRole("button", { name: "Play camera, Atlas" });
  await user.click(tile("Atlas").getByRole("button", { name: "Float camera, Atlas" }));
  const viewer = await screen.findByRole("region", { name: "Atlas camera" });
  expect(within(viewer).getByRole("img", { name: "Live camera" })).toBeTruthy();
  expect(tile("Atlas").getByText("Playing in floating view")).toBeTruthy();
  await user.click(within(viewer).getByRole("button", { name: "Close" }));
  expect(viewer.isConnected).toBe(false);
  expect(tile("Atlas").getByRole("img", { name: "Live camera" })).toBeTruthy();
  expect(document.activeElement).toBe(tile("Atlas").getByRole("button", { name: "Float camera, Atlas" }));
  expect(api.sent("POST", "/api/printers/1/controls")).toHaveLength(0);

  await user.click(tile("Atlas").getByRole("button", { name: "Float camera, Atlas" }));
  await user.click(tile("Atlas").getByRole("button", { name: "Return floating camera, Atlas" }));
  expect(screen.queryByRole("region", { name: "Atlas camera" })).toBeNull();
  expect(tile("Atlas").getByRole("img", { name: "Live camera" })).toBeTruthy();
});

test("closing a floating feed whose source is filtered out returns focus to Cameras", async () => {
  const { user } = openFleet();
  const cameras = await screen.findByRole("button", { name: "Cameras" });
  await user.click(cameras);
  await screen.findAllByRole("img", { name: "Live camera" });
  await user.click(tile("Atlas").getByRole("button", { name: "Float camera, Atlas" }));
  await user.type(screen.getByRole("textbox", { name: "Find a printer" }), "Lab");
  const viewer = within(screen.getByRole("region", { name: "Atlas camera" }));
  await user.click(viewer.getByRole("button", { name: "Close" }));
  expect(document.activeElement).toBe(cameras);
});

test("leaving Cameras docks a fleet float without switching on the ordinary card camera", async () => {
  const { user } = openFleet();
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  await screen.findAllByRole("img", { name: "Live camera" });
  await user.click(tile("Atlas").getByRole("button", { name: "Float camera, Atlas" }));
  expect(screen.getByRole("region", { name: "Atlas camera" })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Cards" }));
  expect(screen.queryByRole("region", { name: "Atlas camera" })).toBeNull();
  expect(tile("Atlas").getByRole("button", { name: "Camera on Atlas", pressed: false })).toBeTruthy();
  await user.click(screen.getByRole("button", { name: "Cameras" }));
  expect(tile("Atlas").getByRole("img", { name: "Live camera" })).toBeTruthy();
});

test("a floating feed resumes after its printer reconnects", async () => {
  const { stream, user } = openFleet({ live_feeds: "limited", max_live_feeds: 1 });
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  await screen.findByRole("img", { name: "Live camera" });
  await user.click(tile("Atlas").getByRole("button", { name: "Float camera, Atlas" }));
  const viewer = await screen.findByRole("region", { name: "Atlas camera" });

  act(() => stream.send("printer", { ...atlas, status: "unavailable" }));
  await tile("Atlas").findByText("Printer offline");
  expect(viewer.isConnected).toBe(false);
  expect(tile("Lab").getByRole("img", { name: "Live camera" })).toBeTruthy();

  act(() => stream.send("printer", atlas));
  const resumed = await screen.findByRole("region", { name: "Atlas camera" });
  expect(within(resumed).getByRole("img", { name: "Live camera" })).toBeTruthy();
  expect(tile("Atlas").getByText("Playing in floating view")).toBeTruthy();
  expect(tile("Lab").queryByRole("img", { name: "Live camera" })).toBeNull();
});

test.each([
  ["deleting the printer", "removed", { id: atlas.id }],
  ["removing its camera", "printer", { ...atlas, camera: null }],
])("%s releases the floating viewer even if the camera is added again", async (_reason, event, update) => {
  const { stream, user } = openFleet();
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  await screen.findAllByRole("img", { name: "Live camera" });
  await user.click(tile("Atlas").getByRole("button", { name: "Float camera, Atlas" }));
  const viewer = await screen.findByRole("region", { name: "Atlas camera" });
  act(() => stream.send(event, update));
  await waitFor(() => expect(viewer.isConnected).toBe(false));
  act(() => stream.send("printer", atlas));
  await waitFor(() => expect(tile("Atlas").getByRole("img", { name: "Live camera" })).toBeTruthy());
  expect(screen.queryByRole("region", { name: "Atlas camera" })).toBeNull();
});

test("the full card's camera button can start and stop a paused feed", async () => {
  const { api, user } = openFleet({ live_feeds: "paused" });
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  await screen.findByRole("button", { name: "Play camera, Atlas" });
  await user.click(tile("Atlas").getByRole("button", { name: "Show full card, Atlas" }));
  const cameraButton = tile("Atlas").getByRole("button", { name: "Camera on Atlas", pressed: false });
  await user.click(cameraButton);
  expect(tile("Atlas").getByRole("img", { name: "Live camera" })).toBeTruthy();
  await user.click(cameraButton);
  expect(tile("Atlas").queryByRole("img", { name: "Live camera" })).toBeNull();
  await user.click(cameraButton);
  expect(tile("Atlas").getByRole("img", { name: "Live camera" })).toBeTruthy();
  expect(api.sent("POST", "/api/printers/1/controls")).toHaveLength(0);
});

test("narrow Cameras keeps an offer to fill the screen instead of floating", async () => {
  const { happyDOM, innerWidth } = window as unknown as GlobalWindow;
  happyDOM.setViewport({ width: 390 });
  try {
    const { user } = openFleet();
    await user.click(await screen.findByRole("button", { name: "Cameras" }));
    const full = tile("Atlas").getByRole("button", { name: "Full screen, Atlas" });
    expect(tile("Atlas").queryByRole("button", { name: "Float camera, Atlas" })).toBeNull();
    await user.click(full);
    expect(tile("Atlas").getByRole("button", { name: "Exit full screen, Atlas" })).toBeTruthy();
  } finally {
    act(() => happyDOM.setViewport({ width: innerWidth }));
  }
});

test("camera cards and rows show progress and say when a completed plate needs clearing", async () => {
  const { user } = openFleet({}, [
    { ...atlas, job_state: "printing", job_name: "case.3mf", job_progress: 0.4, remaining_seconds: 120 },
    { ...core, job_state: "complete", job_ended_at: 1_700_000_000 },
  ]);
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  const printing = tile("Atlas");
  expect(printing.getByText("case.3mf")).toBeTruthy();
  await user.click(printing.getByRole("button", { name: "Collapse camera, Atlas" }));
  expect(tile("Atlas").getByText(/Printing · 40% ·/)).toBeTruthy();
  expect(tile("Core").getByText(/Finished .+ · Clear the plate/)).toBeTruthy();
});
