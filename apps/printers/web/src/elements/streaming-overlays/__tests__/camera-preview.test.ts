import { expect, test } from "bun:test";
import type { Camera } from "../../../settings/overlay-api";
import { preview } from "./playback-fixture";

const relay = "https://workshop.test/ingress/printers/a%2Fb%20%231/camera";
const mjpeg: Camera = { kind: "mjpeg" };

test.each([null, { kind: "unsupported" }, { kind: "rtsp", buddy: {} }] satisfies (Camera | null)[])(
  "an unavailable or private camera does not start playback (%j)",
  (camera) => {
    const view = preview();
    view.start(camera)();
    expect(view.states).toEqual([]);
    expect(view.sockets).toEqual([]);
    expect(view.host.childElementCount).toBe(0);
  },
);

test("MJPEG uses the workshop relay and becomes live only after the image loads", () => {
  const view = preview();
  const stop = view.start({ ...mjpeg, shown: "https://not-the-relay.test/camera" }, 5);
  const image = view.image();
  expect(image.src).toBe(`${relay}/mjpeg?fps=5`);
  expect(view.states).toEqual(["connecting"]);
  image.dispatchEvent(new Event("load"));
  expect(view.states).toEqual(["connecting", "live"]);
  stop();
  expect(image.hasAttribute("src")).toBe(false);
  expect(view.host.childElementCount).toBe(0);
});

test("a snapshot ignores the FPS cap and camera rotation overrides the native orientation", () => {
  const view = preview();
  const stop = view.start(
    { kind: "snapshot", orientation: { rotation: 0, flip_horizontal: true, flip_vertical: false } },
    5,
    90,
  );
  expect(view.image().src).toBe(`${relay}/mjpeg`);
  expect(view.host.style.getPropertyValue("--overlay-camera-rotate")).toBe("rotate(90deg) scale(-1, 1)");
  expect(view.host.style.getPropertyValue("--overlay-camera-width")).toBe("100cqh");
  expect(view.host.style.getPropertyValue("--overlay-camera-height")).toBe("100cqw");
  stop();
});

test("an MJPEG load failure removes the image and the caller can start a fresh preview", () => {
  const view = preview();
  const stop = view.start(mjpeg);
  const failed = view.image();
  failed.dispatchEvent(new Event("error"));
  expect(view.states).toEqual(["connecting", "unreachable"]);
  expect(view.host.childElementCount).toBe(0);
  stop();

  const stopRetry = view.start(mjpeg);
  const retried = view.image();
  expect(retried).not.toBe(failed);
  failed.dispatchEvent(new Event("load"));
  expect(view.states.at(-1)).toBe("connecting");
  retried.dispatchEvent(new Event("load"));
  expect(view.states.at(-1)).toBe("live");
  stopRetry();
});

test("capped H.264 preview displays JPEGs, waits without reconnecting, and recovers on a new frame", async () => {
  const view = preview();
  const stop = view.start({ kind: "rtsp" }, 5);
  const socket = view.socket();
  const image = view.image();
  expect(socket.url.href).toBe("wss://workshop.test/ingress/printers/a%2Fb%20%231/camera/stream?fps=5");
  expect(socket.binaryType).toBe("arraybuffer");

  socket.receive(Uint8Array.of(255, 216, 255, 217).buffer);
  const firstUrl = image.src;
  const jpeg = view.urls.get(firstUrl);
  if (!(jpeg instanceof Blob)) throw new Error("Expected the relay bytes as an image blob");
  expect(jpeg.type).toBe("image/jpeg");
  expect(new Uint8Array(await jpeg.arrayBuffer())).toEqual(Uint8Array.of(255, 216, 255, 217));
  expect(view.states).toEqual(["connecting"]);
  image.dispatchEvent(new Event("load"));
  view.clock.advance(11999);
  expect(view.states.at(-1)).toBe("live");
  view.clock.advance(1);
  expect(view.states.at(-1)).toBe("waiting");
  expect(socket.closed).toBe(false);

  socket.receive(Uint8Array.of(255, 216, 1, 255, 217).buffer);
  image.dispatchEvent(new Event("load"));
  expect(view.states).toEqual(["connecting", "live", "waiting", "live"]);
  expect(image.src).not.toBe(firstUrl);
  expect([...view.urls.keys()]).toEqual([image.src]);

  stop();
  socket.receive(new ArrayBuffer(4));
  image.dispatchEvent(new Event("load"));
  view.clock.advance(12000);
  expect(view.states).toEqual(["connecting", "live", "waiting", "live"]);
  expect(socket.closed).toBe(true);
  expect([...view.urls.keys()]).toEqual([]);
  expect(image.hasAttribute("src")).toBe(false);
  expect(view.host.childElementCount).toBe(0);
});

test("USB reports a stalled continuous stream as unreachable, not waiting", () => {
  const view = preview();
  const stop = view.start({ kind: "usb" });
  const socket = view.socket();
  expect(socket.url.href).toBe("wss://workshop.test/ingress/printers/a%2Fb%20%231/camera/stream");
  view.clock.advance(11000);
  socket.receive(new ArrayBuffer(4));
  view.image().dispatchEvent(new Event("load"));
  view.clock.advance(1000);
  expect(view.states.at(-1)).toBe("live");
  view.clock.advance(11000);
  expect(view.states).toEqual(["connecting", "live", "unreachable"]);
  expect(socket.closed).toBe(true);
  expect(view.host.childElementCount).toBe(0);
  expect([...view.urls.keys()]).toEqual([]);
  stop();
});

test("JPEG socket rejects non-binary messages as unreachable", () => {
  const view = preview();
  const stop = view.start({ kind: "rtsp" }, 5);
  const socket = view.socket();
  socket.receive('{"error":"offline"}');
  expect(view.states).toEqual(["connecting", "unreachable"]);
  expect(socket.closed).toBe(true);
  expect(view.host.childElementCount).toBe(0);
  stop();
});

test("JPEG socket construction failure reports unreachable without leaving an image", () => {
  const view = preview({ failSocket: true });
  const stop = view.start({ kind: "usb" });
  expect(view.states).toEqual(["connecting", "unreachable"]);
  expect(view.host.childElementCount).toBe(0);
  stop();
});

test("WebRTC switches to the MJPEG relay when its socket closes and removes the fallback when stopped", () => {
  const view = preview();
  const stop = view.start({ kind: "webrtc", mjpeg_fallback: true });
  const socket = view.socket();
  socket.drop();
  expect(socket.closed).toBe(true);
  expect(view.host.childElementCount).toBe(0);
  view.clock.advance(0);
  const image = view.image();
  expect(image.src).toBe(`${relay}/mjpeg`);
  image.dispatchEvent(new Event("load"));
  expect(view.states).toEqual(["connecting", "connecting", "live"]);
  stop();
  expect(image.hasAttribute("src")).toBe(false);
  expect(view.host.childElementCount).toBe(0);
});

test("stopping before the scheduled MJPEG fallback prevents it from mounting", () => {
  const view = preview({ noMediaSource: true });
  const stop = view.start({ kind: "webrtc", mjpeg_fallback: true });
  expect(view.states).toEqual(["connecting", "connecting"]);
  stop();
  view.clock.advance(0);
  expect(view.host.childElementCount).toBe(0);
});
