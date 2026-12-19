import { expect, test } from "bun:test";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { WorkshopScreen } from "../screen";
import { printer } from "./fixtures";
import { workshop } from "./workshop-api";

const camera = { kind: "mjpeg", shown: "http://printer.example/camera" } as const;
const atlas = printer({ id: "1", name: "Atlas", camera, bed_temp: 52, light_on: false });
const lab = printer({ id: "2", name: "Lab", camera, bed_temp: 60, light_on: true });
const core = printer({ id: "3", name: "Core", camera: null, bed_temp: 40 });
const preferencesPath = "/api/printers/camera-preferences";
const profile = "67156da3-620e-499c-889b-8359d95ddd16";

function openFleet(overrides: Record<string, unknown> = {}, printers = [atlas, lab, core]) {
  const api = workshop(printers);
  api.route(`GET ${preferencesPath}`, {
    body: {
      profile_scope: profile,
      live_feeds: "all",
      max_live_feeds: 2,
      snapshot_interval_seconds: 10,
      show_without_camera: true,
      ...overrides,
    },
  });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  return { api, user };
}

function tile(name: string) {
  const heading = screen.getByRole("heading", { name });
  const article = heading.closest("article");
  if (!article) throw new Error(`${name} is not in the fleet`);
  return within(article);
}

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

test("a failed snapshot explains that it is unavailable without opening another live feed", async () => {
  const { user } = openFleet({ live_feeds: "limited", max_live_feeds: 1 });
  await user.click(await screen.findByRole("button", { name: "Cameras" }));
  await screen.findByText("Snapshot unavailable");
  expect(tile("Lab").queryByRole("img", { name: "Live camera" })).toBeNull();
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
