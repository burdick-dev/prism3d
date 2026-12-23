import { afterEach, expect, test } from "bun:test";
import { fireEvent, waitFor } from "@testing-library/dom";
import { cleanCameras, mjpeg, mount, printer, session, tick } from "./fixture";

afterEach(cleanCameras);

test("the first MJPEG frame marks live playback without replacing the ingress relay", async () => {
  const { camera, screen } = mount();
  const picture = await screen.findByRole<HTMLImageElement>("img", { name: "Live camera" });
  expect(new URL(picture.src).pathname).toBe("/ingress/api/printers/atlas/camera/mjpeg");
  expect(screen.getByRole("status").getAttribute("data-state")).toBe("connecting");
  fireEvent.load(picture);
  await camera.updateComplete;
  expect(screen.queryByRole("status")).toBeNull();
  expect(screen.getByRole("img", { name: "Live camera" })).toBe(picture);
});

test("a new live revision replaces the relay, but a still-only change leaves it playing", async () => {
  const { camera, screen } = mount({
    setup: (element) => {
      element.camera = { ...mjpeg, revision: "first" };
    },
  });
  const first = await screen.findByRole("img", { name: "Live camera" });
  camera.camera = { ...mjpeg, revision: "first", still_revision: "changed" };
  await camera.updateComplete;
  expect(screen.getByRole("img", { name: "Live camera" })).toBe(first);
  camera.camera = { ...mjpeg, revision: "second" };
  await camera.updateComplete;
  expect(first.hasAttribute("src")).toBe(false);
  expect(screen.getByRole("img", { name: "Live camera" })).not.toBe(first);
});

test("losing access and disconnecting both close the underlying image request", async () => {
  const { camera, screen, runtime } = mount();
  const first = await screen.findByRole("img", { name: "Live camera" });
  runtime.setSession(null);
  await screen.findByRole("status");
  expect(first.hasAttribute("src")).toBe(false);
  expect(screen.queryByRole("img")).toBeNull();
  runtime.setSession({ ...session, epoch: 2 });
  const picture = await screen.findByRole("img", { name: "Live camera" });
  camera.remove();
  expect(picture.hasAttribute("src")).toBe(false);
});

test("preview reports LAN Liveview and retries without card controls", async () => {
  let reason: string | undefined = "liveview";
  const { screen } = mount({
    setup: (camera) => {
      camera.presentation = "preview";
    },
    fetch: async () => (reason ? Response.json({ error: reason }) : new Response(null, { status: 204 })),
  });
  fireEvent.error(await screen.findByRole("img", { name: "Live camera" }));
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-state")).toBe("liveview"));
  expect(screen.queryByRole("button", { name: "Zoom in" })).toBeNull();
  reason = undefined;
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  fireEvent.load(await screen.findByRole("img", { name: "Live camera" }));
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
});

test("a late JPEG diagnosis from before retry cannot replace the new picture", async () => {
  const answer = Promise.withResolvers<Response>();
  const started = Promise.withResolvers<RequestInit>();
  const { screen } = mount({
    fetch: async (_url, init) => {
      started.resolve(init);
      return answer.promise;
    },
  });
  fireEvent.error(await screen.findByRole("img", { name: "Live camera" }));
  const request = await started.promise;
  fireEvent.click(await screen.findByRole("button", { name: "Try again" }));
  const picture = await screen.findByRole("img", { name: "Live camera" });
  fireEvent.load(picture);
  expect(request.signal?.aborted).toBe(true);
  answer.resolve(Response.json({ error: "certificate" }));
  await tick();
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.getByRole("img", { name: "Live camera" })).toBe(picture);
});

test.each([
  ["page", "not-jpeg"],
  ["certificate", "certificate"],
])("a JPEG-only camera reports %s, then retries the same snapshot relay", async (code, state) => {
  const { screen } = mount({
    setup: (camera) => {
      camera.camera = { kind: "snapshot", shown: "Still camera" };
    },
    fetch: async () => Response.json({ error: code }),
  });
  fireEvent.error(await screen.findByRole("img", { name: "Camera snapshots" }));
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-state")).toBe(state));
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  const still = await screen.findByRole<HTMLImageElement>("img", { name: "Camera snapshots" });
  expect(new URL(still.src).pathname).toBe("/ingress/api/printers/atlas/camera/mjpeg");
  fireEvent.load(still);
  await waitFor(() => expect(screen.queryByRole("status")).toBeNull());
  expect(screen.queryByRole("img", { name: "Live camera" })).toBeNull();
});

test("an unsupported format opens no media and has no retry", async () => {
  const { screen } = mount({
    setup: (camera) => {
      camera.camera = { kind: "unsupported", shown: "rtsps://printer.invalid/stream" };
    },
  });
  expect((await screen.findByRole("alert")).getAttribute("data-state")).toBe("unsupported");
  expect(screen.queryByRole("img")).toBeNull();
  expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
});

test("the feed captures the zoom wheel and keeps that zoom when the image is retried", async () => {
  const { camera, screen } = mount();
  const picture = await screen.findByRole("img", { name: "Live camera" });
  expect(fireEvent.wheel(picture, { deltaY: -100, cancelable: true })).toBe(false);
  await camera.updateComplete;
  expect(screen.getByRole("button", { name: "Zoom out" }).hasAttribute("disabled")).toBe(false);
  fireEvent.error(picture);
  fireEvent.click(await screen.findByRole("button", { name: "Try again" }));
  expect(await screen.findByRole("img", { name: "Live camera" })).not.toBe(picture);
  expect(screen.getByRole("button", { name: "Zoom out" }).hasAttribute("disabled")).toBe(false);
});

test("unavailable video falls back to MJPEG only for the current WebRTC camera that offers it", async () => {
  const { camera, screen } = mount({
    setup: (camera) => {
      camera.printer = printer({ camera: { kind: "webrtc", shown: "Chamber", mjpeg_fallback: true } });
    },
  });
  // The simulated browser has neither MediaSource nor ManagedMediaSource.
  const fallback = await screen.findByRole<HTMLImageElement>("img", { name: "Live camera" });
  expect(new URL(fallback.src).pathname).toBe("/ingress/api/printers/atlas/camera/mjpeg");
  camera.printer = printer({ camera: { kind: "webrtc", shown: "Chamber" } });
  await waitFor(() => expect(screen.getByRole("alert").getAttribute("data-state")).toBe("unplayable"));
  expect(fallback.hasAttribute("src")).toBe(false);
  expect(screen.queryByRole("img")).toBeNull();
});
