import { expect, test } from "bun:test";
import { within } from "@testing-library/dom";
import { codecHello, fakeBrowser, videoMime } from "../../../overlay/__tests__/camera-browser";
import { playOverlay } from "../media";
import type { SharedCamera } from "../read";

function playback(camera: SharedCamera, fps = 0, options?: Parameters<typeof fakeBrowser>[0]) {
  const host = document.createElement("div");
  const screen = within(host);
  const fake = fakeBrowser(options);
  const stop = playOverlay(host, { camera, fps, token: "example-bearer" }, fake.browser);
  return {
    ...fake,
    ...screen,
    stop,
    opened() {
      const socket = fake.sockets.at(-1);
      if (!socket) throw new Error("Expected the overlay WebSocket");
      return socket;
    },
  };
}

test("capped playback sends the secret only after upgrade and reconnects after a blocked socket", () => {
  const view = playback({ kind: "usb" }, 2, { failAt: 2 });
  const first = view.opened();
  expect(first.url.href).toBe("ws://localhost/api/overlay/stream?fps=2");
  expect(first.binaryType).toBe("arraybuffer");
  expect(first.sent).toEqual([]);
  first.upgrade();
  expect(first.sent).toEqual(["example-bearer"]);
  first.drop();
  expect(first.closed).toBe(true);
  expect(view.queryByAltText("")).toBeNull();
  view.clock.advance(6000);
  const retried = view.opened();
  expect(retried).not.toBe(first);
  expect(retried.url.href).toBe(first.url.href);
  view.stop();
  retried.upgrade();
  expect(retried.closed).toBe(true);
  expect(retried.sent).toEqual([]);
});

test("without MediaSource, the WebRTC fallback stays on the bearer relay and omits fps for Original", () => {
  const view = playback({ kind: "webrtc", mjpeg_fallback: true }, 0, { noMediaSource: true });
  expect(view.queryByLabelText("Camera")).toBeNull();
  view.clock.advance(0);
  const socket = view.opened();
  expect(socket.url.href).toBe("ws://localhost/api/overlay/stream?fallback=true");
  socket.upgrade();
  expect(socket.sent).toEqual(["example-bearer"]);
  view.stop();
});

test("capped WebRTC keeps the cap on its JPEG fallback and renders a replacement frame", async () => {
  const view = playback({ kind: "webrtc", mjpeg_fallback: true }, 5);
  const first = view.opened();
  const image = view.getByAltText<HTMLImageElement>("");
  const frame = Uint8Array.of(255, 216, 255, 217);
  first.receive(frame.buffer);
  const url = image.src;
  const blob = view.urls.get(url);
  if (!(blob instanceof Blob)) throw new Error("Expected a blob for the capped relay frame");
  expect(blob.type).toBe("image/jpeg");
  expect(new Uint8Array(await blob.arrayBuffer())).toEqual(frame);
  first.receive('{"error":"offline"}');
  expect(view.urls.has(url)).toBe(false);

  view.clock.advance(0);
  const fallback = view.opened();
  expect(fallback.url.href).toBe("ws://localhost/api/overlay/stream?fps=5&fallback=true");
  fallback.receive(frame.buffer);
  const restored = view.getByAltText<HTMLImageElement>("");
  expect(restored).not.toBe(image);
  expect(view.urls.has(restored.src)).toBe(true);
  view.stop();
  expect(view.urls.size).toBe(0);
});

test("Original H.264 plays authenticated fMP4 and releases the socket and media on stop", () => {
  const view = playback({ kind: "rtsp" });
  const video = view.getByLabelText<HTMLVideoElement>("Camera");
  expect(video.muted && video.autoplay && video.playsInline && video.disableRemotePlayback).toBe(true);
  const socket = view.opened();
  expect(socket.url.href).toBe("ws://localhost/api/overlay/stream");
  socket.upgrade();
  expect(socket.sent).toEqual(["example-bearer"]);
  socket.receive(codecHello);
  const source = view.media[0];
  if (!source) throw new Error("Expected the relay to create a MediaSource");
  source.open();
  const frame = new ArrayBuffer(16);
  socket.receive(frame);
  expect(source.mime).toBe(videoMime);
  expect(source.buffer.frames).toEqual([frame]);
  view.stop();
  expect(view.queryByLabelText("Camera")).toBeNull();
  expect(socket.closed).toBe(true);
  expect(view.urls.size).toBe(0);
});
