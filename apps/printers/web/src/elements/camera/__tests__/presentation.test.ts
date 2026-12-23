import { afterEach, expect, test } from "bun:test";
import { fireEvent, within } from "@testing-library/dom";
import { noDetails } from "../../../fleet-data/details";
import { cleanCameras, mount, printer } from "./fixture";

afterEach(cleanCameras);

test("on a phone, fullscreen and Escape keep the same card feed and restore focus", async () => {
  const { camera, screen, doc } = mount({ viewport: { width: 390 } });
  const button = await screen.findByRole("button", { name: "Full screen", pressed: false });
  const picture = screen.getByRole("img", { name: "Live camera" });
  expect(screen.queryByRole("button", { name: "Float the camera" })).toBeNull();
  button.focus();
  fireEvent.click(button);
  await camera.updateComplete;
  expect(screen.getByRole("button", { name: "Full screen", pressed: true })).toBe(button);
  expect(screen.getByRole("img", { name: "Live camera" })).toBe(picture);
  fireEvent.keyDown(doc, { key: "Escape" });
  await camera.updateComplete;
  expect(screen.getByRole("button", { name: "Full screen", pressed: false })).toBe(button);
  expect(doc.activeElement).toBe(button);
});

test("a paused tile begins playback without leaving fullscreen", async () => {
  const { camera, screen } = mount({
    viewport: { width: 390 },
    setup: (camera) => {
      camera.presentation = "tile";
      camera.playback = "pause";
    },
  });
  camera.addEventListener("printers-camera-action", (event) => {
    if (event instanceof CustomEvent && event.detail.action === "play") camera.playback = "live";
  });
  const button = await screen.findByRole("button", { name: "Full screen, Atlas" });
  fireEvent.click(button);
  fireEvent.click(await screen.findByRole("button", { name: "Play camera, Atlas" }));
  await screen.findByRole("img", { name: "Live camera" });
  expect(screen.getByRole("button", { name: "Exit full screen, Atlas", pressed: true })).toBe(button);
});

test("tile actions identify the printer and focus can return to its row", async () => {
  const { camera, screen, doc } = mount({
    setup: (camera) => {
      camera.presentation = "tile";
    },
  });
  const actions: unknown[] = [];
  doc.addEventListener("printers-camera-action", (event) => {
    if (event instanceof CustomEvent) actions.push(event.detail);
  });
  const first = await screen.findByRole("img", { name: "Live camera" });
  fireEvent.click(screen.getByRole("button", { name: "Collapse camera, Atlas" }));
  expect(actions).toEqual([{ printerId: "atlas", action: "collapse" }]);
  camera.presentation = "row";
  expect(await camera.focusAction("reopen")).toBe(true);
  expect(doc.activeElement).toBe(screen.getByRole("button", { name: "Open camera, Atlas" }));
  expect(first.hasAttribute("src")).toBe(false);
  expect(screen.queryByRole("img")).toBeNull();
});

test("the floating viewer keeps the printer job and confirmed light controls", async () => {
  let toggled = false;
  const { camera, screen } = mount({
    setup: (camera) => {
      camera.presentation = "floating";
      camera.printer = printer({
        job_state: "printing",
        job_progress: 0.62,
        job_name: "bracket-plate.3mf",
        remaining_seconds: 34 * 60,
        details: { ...noDetails, layer: 112, total_layers: 180 },
      });
      camera.light = {
        on: false,
        onToggle: () => {
          toggled = true;
        },
      };
    },
  });
  const feed = within(await screen.findByRole("region", { name: "Atlas camera" }));
  expect(feed.getByRole("heading", { name: "Atlas" })).not.toBeNull();
  expect(feed.getByRole("progressbar", { name: "Job progress", value: { now: 62 } })).not.toBeNull();
  expect(feed.getByTitle("bracket-plate.3mf · Layer 112 of 180")).not.toBeNull();
  fireEvent.click(feed.getByRole("button", { name: "Zoom in" }));
  await camera.updateComplete;
  expect(feed.getByRole("button", { name: "Full screen" }).getAttribute("aria-pressed")).toBe("false");
  fireEvent.click(feed.getByRole("button", { name: "Light", pressed: false }));
  expect(toggled).toBe(true);
  expect(feed.getByRole("button", { name: "Close" })).not.toBeNull();
});

test.each([
  ["printing", "connected", 0, null, true],
  ["printing", "connected", 0, "Homing", false],
  ["printing", "unavailable", 0.62, null, false],
] as const)(
  "job overlay follows the current status %s/%s and preparation %s",
  async (job, status, progress, preparing, showProgress) => {
    const { screen } = mount({
      setup: (camera) => {
        camera.presentation = "tile";
        camera.printer = printer({
          status,
          job_state: job,
          job_progress: progress,
          job_name: "part.3mf",
          details: { ...noDetails, preparing },
        });
      },
    });
    await screen.findByRole("heading", { name: "Atlas" });
    const progressBar = screen.queryByRole("progressbar", { value: { now: progress * 100 } });
    expect(progressBar !== null).toBe(showProgress);
    expect(screen.queryByTitle("part.3mf") !== null).toBe(status === "connected");
  },
);

test("arrow keys move and resize the viewer, and a new printer gets default geometry", async () => {
  const { camera, screen } = mount({
    setup: (camera) => {
      camera.presentation = "floating";
    },
  });
  const viewer = await screen.findByRole<HTMLElement>("region", { name: "Atlas camera" });
  const defaults = [viewer.style.left, viewer.style.top, viewer.style.width];
  const move = screen.getByRole("button", { name: "Move floating camera" });
  fireEvent.keyDown(move, { key: "ArrowLeft" });
  fireEvent.keyDown(move, { key: "ArrowUp" });
  fireEvent.keyDown(screen.getByRole("button", { name: "Resize floating camera" }), { key: "ArrowLeft" });
  await camera.updateComplete;
  expect([viewer.style.left, viewer.style.top, viewer.style.width]).toEqual(["752px", "530.5px", "392px"]);
  camera.printer = printer({ id: "new", name: "New printer" });
  const next = await screen.findByRole<HTMLElement>("region", { name: "New printer camera" });
  expect([next.style.left, next.style.top, next.style.width]).toEqual(defaults);
});

test("moving and resizing a viewer never leaves it beyond a shortened viewport", async () => {
  const { camera, screen, setViewport } = mount({
    setup: (camera) => {
      camera.presentation = "floating";
    },
  });
  const viewer = await screen.findByRole<HTMLElement>("region", { name: "Atlas camera" });
  const move = screen.getByRole("button", { name: "Move floating camera" });
  const resize = screen.getByRole("button", { name: "Resize floating camera" });
  fireEvent.pointerDown(move, { pointerId: 1, button: 0, clientX: 400, clientY: 500 });
  fireEvent.pointerMove(move, { pointerId: 1, clientX: -500, clientY: -500 });
  fireEvent.pointerUp(move, { pointerId: 1 });
  fireEvent.pointerDown(resize, { pointerId: 2, button: 0, clientX: 400, clientY: 500 });
  fireEvent.pointerMove(resize, { pointerId: 2, clientX: 500, clientY: 550 });
  fireEvent.pointerUp(resize, { pointerId: 2 });
  await camera.updateComplete;
  expect([viewer.style.left, viewer.style.top]).toEqual(["0px", "0px"]);
  expect(Number.parseFloat(viewer.style.width)).toBeGreaterThan(408);
  setViewport({ height: 200 });
  await camera.updateComplete;
  expect(Number.parseFloat(viewer.style.top) + (Number.parseFloat(viewer.style.width) * 9) / 16).toBeLessThanOrEqual(
    200,
  );
});
