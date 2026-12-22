import { describe, expect, test } from "bun:test";
import { act, fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import type { GlobalWindow } from "happy-dom";
import { StrictMode } from "react";
import { fakeApi } from "../../../__tests__/fake-api";
import type { Camera } from "../../data/printers";
import * as cameras from "../camera";

const { CameraView } = cameras;

const mjpeg: Camera = { kind: "mjpeg", shown: "http://u1.local/webcam/" };

test("on phones the card offers full screen instead of Float without reopening the feed", async () => {
  const { happyDOM, innerWidth } = window as unknown as GlobalWindow;
  happyDOM.setViewport({ width: 390 });
  try {
    render(<CameraView printerId="1" camera={mjpeg} light={null} onFloat={() => {}} />);
    expect(screen.queryByRole("button", { name: "Float the camera" }) === null).toBe(true);
    const picture = screen.getByRole("img", { name: "Live camera" });
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Full screen", pressed: false }));
    expect(screen.getByRole("button", { name: "Full screen", pressed: true })).toBeTruthy();
    expect(screen.getByRole("img", { name: "Live camera" })).toBe(picture);
    await user.keyboard("{Escape}");
    expect(screen.getByRole("button", { name: "Full screen", pressed: false })).toBeTruthy();
  } finally {
    act(() => happyDOM.setViewport({ width: innerWidth }));
  }
});

test("a composable camera surface keeps feeding media and retry without card chrome", async () => {
  expect(cameras.CameraSurface).toBeFunction();
  const api = fakeApi({ "GET /api/printers/1/camera/failure": { body: { error: "liveview" } } });
  render(<cameras.CameraSurface printerId="1" camera={mjpeg} overlay={() => <button type="button">Close</button>} />);
  expect(screen.queryByRole("button", { name: "Zoom in" })).toBeNull();
  expect(screen.queryByText(/MJPEG/)).toBeNull();
  fireEvent.error(screen.getByRole("img", { name: "Live camera" }));
  await screen.findByText(/LAN Mode Liveview/);
  expect(screen.getByRole("button", { name: "Close" })).toBeTruthy();
  api.route("GET /api/printers/1/camera/failure", { body: { error: "page" } });
  await userEvent.setup().click(screen.getByRole("button", { name: "Try again" }));
  expect(screen.getByRole("img", { name: "Live camera" })).toBeTruthy();
});

function view(camera: Camera) {
  return render(<CameraView printerId="1" camera={camera} light={null} />);
}

describe("a camera Prism3D cannot show", () => {
  test.each([
    ["rtsps://u1.local/stream", "Prism3D can't show this kind of camera yet (RTSPS)."],
    ["https://u1.local/live/index.m3u8", "Prism3D can't show this kind of camera yet (HLS)."],
    ["http://u1.local/video.webm", "Prism3D can't show this camera's video format yet."],
  ])("%s says why, with no Try again and no picture", (shown, message) => {
    view({ kind: "unsupported", shown });
    expect(screen.getByRole("alert").textContent).toBe(message);
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
    expect(screen.queryByRole("img")).toBeNull();
    expect(screen.getByText("Not shown yet")).toBeTruthy();
  });
});

test("a new camera revision reopens a redacted feed, but a still-only change leaves it playing", () => {
  const source = { kind: "snapshot", shown: "", revision: "first" } as const;
  const { rerender } = view(source);
  const image = screen.getByRole("img", { name: "Camera snapshots" });
  fireEvent.load(image);
  const secondary = { ...source, still_revision: "changed" };
  rerender(<CameraView printerId="1" camera={secondary} light={null} />);
  expect(screen.getByRole("img", { name: "Camera snapshots" })).toBe(image);
  const replacement = { ...source, revision: "second" };
  rerender(<CameraView printerId="1" camera={replacement} light={null} />);
  expect(image.getAttribute("src")).toBeNull();
  expect(screen.getByRole("status").getAttribute("data-state")).toBe("connecting");
});

test("JPEG snapshots use the shared relay, preserve zoom on retry and never claim to be live", async () => {
  fakeApi({ "GET /api/printers/1/camera/failure": { body: { error: "unreachable" } } });
  const user = userEvent.setup();
  const { unmount } = view({ kind: "snapshot", shown: "https://camera.example" });
  const picture = screen.getByRole("img", { name: "Camera snapshots" });
  expect(picture.getAttribute("src")).toBe("/api/printers/1/camera/mjpeg");
  fireEvent.load(picture);
  expect(screen.getByText("Snapshots · ~1 s")).toBeTruthy();
  expect(screen.queryByText("Live")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Zoom in" }));
  fireEvent.error(picture);
  expect((await screen.findByRole("alert")).getAttribute("data-state")).toBe("unreachable");
  expect(screen.queryByText("Snapshots · ~1 s")).toBeNull();
  await user.click(screen.getByRole("button", { name: "Try again" }));
  const retry = screen.getByRole("img", { name: "Camera snapshots" });
  expect(retry.getAttribute("src")).toBe("/api/printers/1/camera/mjpeg");
  fireEvent.load(retry);
  expect(retry.style.transform).toBe("translate(0px, 0px) scale(1.25)");
  expect(screen.getByText("Snapshots · ~1 s")).toBeTruthy();
  expect(screen.queryByRole("alert")).toBeNull();
  unmount();
  expect(retry.getAttribute("src")).toBeNull();
});

test("a non-JPEG reply prompts a snapshot correction, then allows retry without switching to video", async () => {
  fakeApi({ "GET /api/printers/1/camera/failure": { body: { error: "page" } } });
  view({ kind: "snapshot", shown: "https://camera.example" });
  fireEvent.error(screen.getByRole("img", { name: "Camera snapshots" }));
  await screen.findByText(/did not return a JPEG/);
  await userEvent.setup().click(screen.getByRole("button", { name: "Try again" }));
  fireEvent.load(screen.getByRole("img", { name: "Camera snapshots" }));
  expect(screen.getByText("Snapshots · ~1 s")).toBeTruthy();
});

describe("the feed", () => {
  test("without MediaSource, fallback follows the current camera's capability, not a previous feed", () => {
    const camera: Camera = { kind: "webrtc", shown: "Chamber" };
    const renderCamera = (source: Camera) => (
      <StrictMode>
        <CameraView printerId="1" camera={source} light={null} />
      </StrictMode>
    );
    const { rerender } = render(renderCamera({ ...camera, mjpeg_fallback: true }));
    const image = screen.getByRole("img", { name: "Live camera" });
    expect(image.getAttribute("src")).toBe("/api/printers/1/camera/mjpeg");
    fireEvent.load(image);
    expect(screen.getByText("MJPEG · through Prism3D")).toBeTruthy();
    rerender(renderCamera(camera));
    expect(image.getAttribute("src")).toBeNull();
    expect(screen.getByRole("alert").getAttribute("data-state")).toBe("unplayable");
    expect(screen.getByText("WebRTC · through Prism3D")).toBeTruthy();
    expect(screen.queryByRole("img")).toBeNull();
    rerender(renderCamera({ kind: "rtsp", shown: "Rear", mjpeg_fallback: true }));
    expect(screen.getByRole("alert").getAttribute("data-state")).toBe("unplayable");
    expect(screen.queryByRole("img")).toBeNull();
  });

  test("the first image marks the camera live without replacing the stream", () => {
    view(mjpeg);
    const picture = screen.getByRole("img", { name: "Live camera" });
    expect(screen.getByRole("status").textContent).toBe("Connecting to the camera…");
    fireEvent.load(picture);
    expect(screen.getByText("Live")).toBeTruthy();
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.getByRole("img", { name: "Live camera" })).toBe(picture);
  });

  test("keeps the wheel for zooming instead of scrolling the page", () => {
    const { container } = view(mjpeg);
    const feed = container.querySelector(".camera-feed") as HTMLElement;
    // fireEvent says false when a listener called preventDefault.
    expect(fireEvent.wheel(feed, { deltaY: -100 })).toBe(false);
  });

  test("clears the image's source when it leaves, so the request stops", () => {
    const { unmount } = view(mjpeg);
    const image = screen.getByRole("img", { name: "Live camera" });
    expect(image.getAttribute("src")).toBe("/api/printers/1/camera/mjpeg");
    unmount();
    expect(image.getAttribute("src")).toBeNull();
  });

  test("says when the printer turned the camera away, and Try again starts a new feed", async () => {
    const api = fakeApi({ "GET /api/printers/1/camera/failure": { body: { error: "liveview" } } });
    view(mjpeg);
    fireEvent.error(screen.getByRole("img", { name: "Live camera" }));
    expect((await screen.findByRole("alert")).getAttribute("data-state")).toBe("liveview");
    api.route("GET /api/printers/1/camera/failure", { body: { error: "page" } });
    await userEvent.setup().click(screen.getByRole("button", { name: "Try again" }));
    expect(screen.getByRole("img", { name: "Live camera" })).toBeTruthy();
    expect(screen.getByRole("status").textContent).toBe("Connecting to the camera…");
  });

  test("a JPEG camera reports its certificate failure and can retry after a correction", async () => {
    const api = fakeApi({ "GET /api/printers/1/camera/failure": { body: { error: "certificate" } } });
    view({ kind: "mjpeg", shown: "bambu-chamber://printer.local:6000/" });
    fireEvent.error(screen.getByRole("img", { name: "Live camera" }));
    expect((await screen.findByRole("alert")).getAttribute("data-state")).toBe("certificate");
    api.route("GET /api/printers/1/camera/failure", { status: 204 });
    await userEvent.setup().click(screen.getByRole("button", { name: "Try again" }));
    fireEvent.load(screen.getByRole("img", { name: "Live camera" }));
    expect(screen.getByText("Live")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  test("a failure reply from before Retry cannot replace the new picture", async () => {
    const reply = Promise.withResolvers<{ body: { error: string } }>();
    fakeApi({ "GET /api/printers/1/camera/failure": () => reply.promise });
    view(mjpeg);
    fireEvent.error(screen.getByRole("img", { name: "Live camera" }));
    await userEvent.setup().click(screen.getByRole("button", { name: "Try again" }));
    const picture = screen.getByRole("img", { name: "Live camera" });
    await act(async () => {
      reply.resolve({ body: { error: "liveview" } });
    });
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.getByRole("img", { name: "Live camera" })).toBe(picture);
  });
});
