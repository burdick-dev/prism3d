import { afterEach, expect, test } from "bun:test";
import { fireEvent } from "@testing-library/dom";
import type { PrinterError } from "../../../fleet-data/errors";
import { personalPrinter } from "../../../fleet-data/fleet-printer";
import type { PrusaPrinter } from "../../../fleet-data/prusa-fleet";
import { cleanCameras, mount, printer } from "./fixture";

afterEach(cleanCameras);

const warning: PrinterError = {
  message: "fixture.notice",
  category: "camera",
  level: "check",
  place: "camera",
  title: "Camera notice",
  detail: "Check the camera",
};

test("camera notices open the full card and reopening a collapsed row requests its tile", async () => {
  const { camera, screen } = mount({
    setup: (camera) => {
      camera.presentation = "row";
      camera.printer = printer({ errors: [warning] });
    },
  });
  const actions: unknown[] = [];
  camera.addEventListener("printers-camera-action", (event) => {
    if (event instanceof CustomEvent) actions.push(event.detail);
  });
  fireEvent.click(await screen.findByRole("button", { name: "1 notice, Atlas" }));
  fireEvent.click(screen.getByRole("button", { name: "Open camera, Atlas" }));
  expect(actions).toEqual([
    { printerId: "atlas", action: "show-card" },
    { printerId: "atlas", action: "reopen" },
  ]);
});

test.each([true, false])(
  "a printer without a live camera can open its card (cloud snapshot: %s)",
  async (available) => {
    const { camera, screen } = mount({
      setup: (element) => {
        element.presentation = "row";
        element.printer = printer({ camera: null });
        element.hasSnapshot = available;
      },
    });
    const opened = Promise.withResolvers<unknown>();
    camera.addEventListener(
      "printers-camera-action",
      (event) => {
        if (event instanceof CustomEvent) opened.resolve(event.detail);
      },
      { once: true },
    );
    fireEvent.click(await screen.findByRole("button", { name: "Show full card, Atlas" }));
    expect(await opened.promise).toEqual({ printerId: "atlas", action: "show-card" });
    expect(screen.queryByText("No camera") === null).toBe(available);
  },
);

const buddy: PrusaPrinter = {
  id: "private-printer",
  account_id: "fixture-account",
  revision: "one",
  name: "Prusa fixture",
  location: null,
  model: "Core One",
  connection: "via_prusa_connect",
  state: "PRINTING",
  online: true,
  checked_at: "2027-01-01T00:00:00.000Z",
  telemetry: { progress_percent: 12.8, time_remaining_seconds: 1800 },
  camera: { kind: "rtsp", shown: "Buddy fixture", id: "private-camera" },
};

test("Buddy3D overlays use cloud progress and the collapsed row retains its reported status", async () => {
  const { camera, screen } = mount({
    setup: (element) => {
      element.presentation = "tile";
      element.playback = "pause";
      element.printer = personalPrinter(buddy, null);
    },
  });
  await screen.findByRole("progressbar", { name: "Job progress", value: { now: 12.8 } });
  expect(screen.queryByRole("button", { name: "Light" })).toBeNull();
  camera.presentation = "row";
  expect(await camera.focusAction("reopen")).toBe(true);
  expect(screen.getByRole("article", { name: "Prusa fixture" }).hasAttribute("data-snapshot")).toBe(true);
  expect(screen.queryByRole("progressbar")).toBeNull();
});

test("a collapsed local row moves between live progress, finished and offline facts", async () => {
  const { camera, screen } = mount({
    setup: (element) => {
      element.presentation = "row";
      element.printer = printer({ job_state: "printing", job_progress: 0.5, remaining_seconds: 1800 });
    },
  });
  await screen.findByText("Printing · 50% · 30 m left");
  camera.printer = printer({ job_state: "complete", job_ended_at: 0 });
  await screen.findByText(`Finished ${midnight()} · Clear the plate`);
  camera.printer = printer({ status: "unavailable", offline_since: 0 });
  await screen.findByText(`Offline since ${midnight()}`);
  expect(screen.queryByRole("progressbar")).toBeNull();
});

test("a live-capable Buddy3D without cloud job readings does not invent progress", async () => {
  const { screen } = mount({
    setup: (element) => {
      element.presentation = "tile";
      element.playback = "pause";
      element.printer = personalPrinter({ ...buddy, state: "IDLE", telemetry: null }, null);
    },
  });
  await screen.findByRole("button", { name: "Play camera, Prusa fixture" });
  expect(screen.getByText("Buddy3D")).not.toBeNull();
  expect(screen.queryByRole("progressbar")).toBeNull();
});

function midnight() {
  return new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" }).format(new Date(0));
}
