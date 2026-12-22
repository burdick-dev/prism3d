import { expect, test } from "bun:test";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { GlobalWindow } from "happy-dom";
import { nth } from "../../../__tests__/items";
import { printer } from "../../__tests__/fixtures";
import { noDetails } from "../../data/details";
import { FloatingCamera } from "../floating-camera";

const atlas = printer({
  name: "Atlas",
  camera: { kind: "mjpeg", shown: "http://atlas.local/camera" },
  job_state: "printing",
  job_progress: 0.62,
  job_name: "bracket-plate.3mf",
  remaining_seconds: 34 * 60,
  details: { ...noDetails, layer: 112, total_layers: 180 },
});
const viewer = () => screen.getByRole("region", { name: "Atlas camera" });

test("floats only the media, with identity, print stats, light and the three viewer controls", async () => {
  let lightOn = false;
  render(<FloatingCamera printer={atlas} light={{ on: false, onToggle: () => (lightOn = true) }} onDock={() => {}} />);
  const feed = within(viewer());
  expect(feed.getByRole("heading", { name: "Atlas" })).toBeTruthy();
  expect(feed.getByText("Printing")).toBeTruthy();
  expect(feed.getByText("62% · 34 min left")).toBeTruthy();
  expect(feed.getByText("bracket-plate.3mf · Layer 112 of 180")).toBeTruthy();
  expect(feed.getByRole("progressbar").getAttribute("aria-valuenow")).toBe("62");
  expect(feed.queryByText(/MJPEG/)).toBeNull();
  expect(feed.getByRole("button", { name: "Full screen" })).toBeTruthy();
  expect(feed.getByRole("button", { name: "Close" })).toBeTruthy();
  const user = userEvent.setup();
  await user.click(feed.getByRole("button", { name: "Zoom in" }));
  expect(feed.getByRole("img", { name: "Live camera" }).style.transform).toBe("translate(0px, 0px) scale(1.25)");
  await user.click(feed.getByRole("button", { name: "Light" }));
  expect(lightOn).toBe(true);
});

test("moves and resizes by keyboard, then resets when another printer replaces it", async () => {
  const user = userEvent.setup();
  const view = render(<FloatingCamera printer={atlas} light={null} onDock={() => {}} />);
  const before = viewer().style;
  const defaults = [before.left, before.top, before.width];
  act(() => screen.getByRole("button", { name: "Move floating camera" }).focus());
  await user.keyboard("{ArrowLeft}{ArrowUp}");
  expect(Number.parseFloat(viewer().style.left)).toBeLessThan(Number.parseFloat(nth(defaults, 0)));
  expect(Number.parseFloat(viewer().style.top)).toBeLessThan(Number.parseFloat(nth(defaults, 1)));
  act(() => screen.getByRole("button", { name: "Resize floating camera" }).focus());
  await user.keyboard("{ArrowLeft}");
  expect(Number.parseFloat(viewer().style.width)).toBeLessThan(Number.parseFloat(nth(defaults, 2)));
  view.rerender(<FloatingCamera printer={{ ...atlas, id: "2", name: "U1" }} light={null} onDock={() => {}} />);
  const next = screen.getByRole("region", { name: "U1 camera" }).style;
  expect([next.left, next.top, next.width]).toEqual(defaults);
});

test("keeps the whole viewer on screen when dragging and resizing in a short viewport", async () => {
  const { happyDOM, innerHeight } = window as unknown as GlobalWindow;
  try {
    render(<FloatingCamera printer={atlas} light={null} onDock={() => {}} />);
    const move = screen.getByRole("button", { name: "Move floating camera" });
    const resize = screen.getByRole("button", { name: "Resize floating camera" });
    fireEvent.pointerDown(move, { pointerId: 1, button: 0, clientX: 400, clientY: 500 });
    fireEvent.pointerMove(move, { pointerId: 1, clientX: -500, clientY: -500 });
    fireEvent.pointerUp(move, { pointerId: 1 });
    expect([viewer().style.left, viewer().style.top]).toEqual(["0px", "0px"]);
    const initial = Number.parseFloat(viewer().style.width);
    fireEvent.pointerDown(resize, { pointerId: 1, button: 0, clientX: 400, clientY: 500 });
    fireEvent.pointerMove(resize, { pointerId: 1, clientX: 500, clientY: 550 });
    fireEvent.pointerUp(resize, { pointerId: 1 });
    expect(Number.parseFloat(viewer().style.width)).toBeGreaterThan(initial);
    act(() => happyDOM.setViewport({ height: 200 }));
    await waitFor(() => {
      const bottom = Number.parseFloat(viewer().style.top) + Number.parseFloat(viewer().style.width) * (9 / 16);
      expect(bottom).toBeLessThanOrEqual(200);
    });
  } finally {
    act(() => happyDOM.setViewport({ height: innerHeight }));
  }
});
