import { expect, test } from "bun:test";
import { codecHello, preview, setBuffered, videoMime } from "./playback-fixture";

test("uncapped H.264 waits for the codec and source, then appends queued fMP4 frames serially", () => {
  const view = preview();
  const stop = view.start({ kind: "rtsp" });
  const socket = view.socket();
  const video = view.video();
  expect(socket.url.href).toBe("wss://workshop.test/ingress/printers/a%2Fb%20%231/camera/stream");
  expect(socket.binaryType).toBe("arraybuffer");
  expect([video.muted, video.autoplay, video.playsInline, video.disableRemotePlayback]).toEqual([
    true,
    true,
    true,
    true,
  ]);

  socket.receive('{"kind":"notice"}');
  expect(view.media).toEqual([]);
  socket.receive(codecHello);
  const source = view.source();
  const first = Uint8Array.of(1).buffer;
  const second = Uint8Array.of(2).buffer;
  const third = Uint8Array.of(3).buffer;
  socket.receive(first);
  socket.receive(second);
  expect<unknown>(view.urls.get(video.src)).toBe(source);
  expect(source.buffer.frames).toEqual([]);
  source.open();
  expect(source.mime).toBe(videoMime);
  expect(source.buffer.frames).toEqual([first]);
  socket.receive(third);
  expect(source.buffer.frames).toEqual([first]);
  source.buffer.finish();
  expect(source.buffer.frames).toEqual([first, second]);
  source.buffer.finish();
  expect(source.buffer.frames).toEqual([first, second, third]);
  source.buffer.finish();
  expect(view.states).toEqual(["connecting"]);
  video.dispatchEvent(new Event("playing"));
  expect(view.states).toEqual(["connecting", "live"]);
  stop();
});

test("MSE follows the live edge and removes old buffered video", () => {
  const view = preview();
  const stop = view.start({ kind: "rtsp" });
  const video = view.video();
  view.socket().receive(codecHello);
  const source = view.source();
  source.open();
  video.currentTime = 5;
  setBuffered(video, 0, 40.3);
  source.buffer.finish();
  expect(video.currentTime).toBe(40);
  expect(source.buffer.removed).toEqual([[0, 20]]);
  stop();
});

test("MSE makes room and retries the same frame on a recoverable quota error", () => {
  const view = preview();
  const stop = view.start({ kind: "rtsp" });
  const video = view.video();
  view.socket().receive(codecHello);
  const source = view.source();
  source.open();
  video.currentTime = 10;
  setBuffered(video, 0, 10);
  source.buffer.nextError = new DOMException("Quota exhausted", "QuotaExceededError");
  const frame = Uint8Array.of(7).buffer;
  view.socket().receive(frame);
  expect(source.buffer.frames).toEqual([]);
  expect(source.buffer.removed).toEqual([[0, 9]]);
  source.buffer.finish();
  expect(source.buffer.frames).toEqual([frame]);
  expect(view.states).toEqual(["connecting"]);
  stop();
});

test("new codec announcements release the previous source and ignore its late sourceopen", () => {
  const view = preview();
  const stop = view.start({ kind: "rtsp" });
  const socket = view.socket();
  const video = view.video();
  socket.receive(codecHello);
  const previous = view.source();
  const previousUrl = video.src;
  socket.receive(Uint8Array.of(1).buffer);
  socket.receive(codecHello);
  const current = view.source();
  expect(current).not.toBe(previous);
  expect(view.urls.has(previousUrl)).toBe(false);
  previous.open();
  expect(previous.mime).toBeUndefined();

  const frame = Uint8Array.of(2).buffer;
  socket.receive(frame);
  current.open();
  expect(current.buffer.frames).toEqual([frame]);
  stop();
});

test("stopping MSE detaches playback, releases the source, and ignores a late sourceopen", () => {
  const view = preview();
  const stop = view.start({ kind: "rtsp" });
  const socket = view.socket();
  const video = view.video();
  socket.receive(codecHello);
  const source = view.source();
  let unloaded = false;
  video.addEventListener("emptied", () => {
    unloaded = true;
  });
  stop();
  stop();
  source.open();
  socket.drop();
  video.dispatchEvent(new Event("playing"));
  expect(view.states).toEqual(["connecting"]);
  expect(source.mime).toBeUndefined();
  expect(socket.closed).toBe(true);
  expect(video.hasAttribute("src")).toBe(false);
  expect(unloaded).toBe(true);
  expect(view.host.childElementCount).toBe(0);
  expect([...view.urls.keys()]).toEqual([]);
});

test("uses ManagedMediaSource when only it can play the codec", () => {
  const view = preview({ preferManaged: true });
  const stop = view.start({ kind: "rtsp" });
  view.socket().receive(codecHello);
  const source = view.source();
  source.open();
  expect(source.mime).toBe(videoMime);
  expect(view.states).toEqual(["connecting"]);
  stop();
});

test.each([
  ["a relay error", '{"error":"offline"}', "unreachable"],
  ["malformed JSON", "{", "unplayable"],
  ["an unsupported codec", '{"codec":"not_supported"}', "unplayable"],
] as const)("MSE reports %s without keeping the socket or video around", (_, message, failure) => {
  const view = preview();
  const stop = view.start({ kind: "rtsp" });
  const socket = view.socket();
  socket.receive(message);
  expect(view.states).toEqual(["connecting", failure]);
  expect(socket.closed).toBe(true);
  expect(view.host.childElementCount).toBe(0);
  stop();
});

test.each([
  [
    "addSourceBuffer refuses",
    (view: ReturnType<typeof preview>) => {
      const source = view.source();
      source.refuseBuffer = true;
      source.open();
    },
  ],
  [
    "the source buffer signals an error",
    (view: ReturnType<typeof preview>) => {
      const source = view.source();
      source.open();
      source.buffer.dispatchEvent(new Event("error"));
    },
  ],
  [
    "the video signals an error",
    (view: ReturnType<typeof preview>) => {
      view.video().dispatchEvent(new Event("error"));
    },
  ],
  [
    "quota is exceeded without old frames to evict",
    (view: ReturnType<typeof preview>) => {
      const source = view.source();
      source.open();
      source.buffer.nextError = new DOMException("Quota exhausted", "QuotaExceededError");
      view.socket().receive(new ArrayBuffer(1));
    },
  ],
] as const)("MSE reports unplayable when %s", (_, trigger) => {
  const view = preview();
  const stop = view.start({ kind: "rtsp" });
  const socket = view.socket();
  socket.receive(codecHello);
  trigger(view);
  expect(view.states).toEqual(["connecting", "unplayable"]);
  expect(socket.closed).toBe(true);
  expect(view.host.childElementCount).toBe(0);
  expect([...view.urls.keys()]).toEqual([]);
  stop();
});

test("the preview reports a video socket construction failure as unreachable", () => {
  const view = preview({ failSocket: true });
  const stop = view.start({ kind: "rtsp" });
  expect(view.states).toEqual(["connecting", "unreachable"]);
  expect(view.host.childElementCount).toBe(0);
  stop();
});
