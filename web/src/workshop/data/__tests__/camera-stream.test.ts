import { afterEach, beforeEach, expect, jest, test } from "bun:test";
import { type FeedState, playStream } from "../camera-stream";
import { playJpeg } from "../jpeg-stream";

/** A browser WebSocket stand-in that the test speaks through. */
class FakeSocket {
  static last: FakeSocket;
  static blocked = false;
  binaryType = "blob";
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor(readonly url: string) {
    if (FakeSocket.blocked) throw new DOMException("Blocked", "SecurityError");
    FakeSocket.last = this;
  }
  close() {}
  say(data: unknown) {
    this.onmessage?.({ data });
  }
}

/** A source buffer that is full once, the way a browser says so, and finishes each step at once. */
class FakeBuffer extends EventTarget {
  updating = false;
  appended: ArrayBuffer[] = [];
  removed: [number, number][] = [];
  full = 1;
  appendBuffer(piece: ArrayBuffer) {
    if (this.full-- > 0) throw new DOMException("The buffer is full", "QuotaExceededError");
    this.appended.push(piece);
  }
  remove(start: number, end: number) {
    this.removed.push([start, end]);
    queueMicrotask(() => this.dispatchEvent(new Event("updateend")));
  }
}

class FakeMediaSource extends EventTarget {
  static buffer: FakeBuffer;
  static full = false;
  static isTypeSupported() {
    return true;
  }
  constructor() {
    super();
    queueMicrotask(() => this.dispatchEvent(new Event("sourceopen")));
  }
  addSourceBuffer() {
    if (FakeMediaSource.full) throw new DOMException("No source buffers available", "QuotaExceededError");
    FakeMediaSource.buffer = new FakeBuffer();
    return FakeMediaSource.buffer;
  }
}

const scope = globalThis as unknown as Record<string, unknown>;
const saved = { WebSocket: scope["WebSocket"], MediaSource: scope["MediaSource"], objectUrl: URL.createObjectURL };

beforeEach(() => {
  FakeSocket.blocked = false;
  FakeMediaSource.full = false;
  scope["WebSocket"] = FakeSocket;
  scope["MediaSource"] = FakeMediaSource;
  URL.createObjectURL = () => "blob:camera";
});

afterEach(() => {
  scope["WebSocket"] = saved.WebSocket;
  scope["MediaSource"] = saved.MediaSource;
  URL.createObjectURL = saved.objectUrl;
});

/** A video that has played 25 of the 30 seconds it holds. */
function playedVideo() {
  const video = document.createElement("video");
  Object.defineProperty(video, "buffered", { value: { length: 1, start: () => 0, end: () => 30 } });
  video.currentTime = 25;
  return video;
}

test("a full buffer drops what was played and then takes the frame it refused", async () => {
  const states: FeedState[] = [];
  playStream("1", playedVideo(), (state) => states.push(state));
  FakeSocket.last.say(JSON.stringify({ codec: "avc1.42C00A" }));
  await Promise.resolve();
  const frame = new ArrayBuffer(8);
  FakeSocket.last.say(frame);
  await Promise.resolve();
  const buffer = FakeMediaSource.buffer;
  expect(buffer.removed).toEqual([[0, 24]]);
  expect(buffer.appended).toEqual([frame]);
  expect(states).toEqual([]);
});

test("a browser with only a managed media source plays the feed through it", async () => {
  class ManagedSource extends FakeMediaSource {
    static made = 0;
    constructor() {
      super();
      ManagedSource.made += 1;
    }
  }
  scope["MediaSource"] = undefined;
  scope["ManagedMediaSource"] = ManagedSource;
  try {
    const states: FeedState[] = [];
    const stop = playStream("1", playedVideo(), (state) => states.push(state));
    FakeSocket.last.say(JSON.stringify({ codec: "avc1.42C00A" }));
    await Promise.resolve();
    expect(ManagedSource.made).toBe(1);
    expect(states).toEqual([]);
    stop();
  } finally {
    delete scope["ManagedMediaSource"];
  }
});

test("something that is not a media source under the managed name is passed over for the standard one", async () => {
  scope["ManagedMediaSource"] = { isTypeSupported: () => true };
  try {
    const states: FeedState[] = [];
    const stop = playStream("1", playedVideo(), (state) => states.push(state));
    FakeSocket.last.say(JSON.stringify({ codec: "avc1.42C00A" }));
    await Promise.resolve();
    expect(FakeMediaSource.buffer).toBeInstanceOf(FakeBuffer);
    expect(states).toEqual([]);
    stop();
  } finally {
    delete scope["ManagedMediaSource"];
  }
});

test("a browser that blocks the relay reports a playback failure", () => {
  FakeSocket.blocked = true;
  const states: FeedState[] = [];
  const stop = playStream("1", playedVideo(), (state) => states.push(state));
  expect(states).toEqual(["unplayable"]);
  stop();
});

test("USB reports a blocked socket without trying the browser's own camera", () => {
  FakeSocket.blocked = true;
  const states: FeedState[] = [];
  const stop = playJpeg("1", document.createElement("img"), (state) => states.push(state), { fps: 0, usb: true });
  expect(states).toEqual(["unreachable"]);
  stop();
});

test("a long interval between key frames is not a USB capture timeout", () => {
  jest.useFakeTimers();
  try {
    const states: FeedState[] = [];
    const image = document.createElement("img");
    const stop = playJpeg("video", image, (state) => states.push(state), { fps: 2, usb: false });
    jest.advanceTimersByTime(15000);
    FakeSocket.last.say(new ArrayBuffer(10));
    expect(states).toEqual([]);
    expect(image.src).toBe("blob:camera");
    stop();
    playJpeg("usb", image, (state) => states.push(state), { fps: 2, usb: true });
    FakeSocket.last.say(new ArrayBuffer(10));
    jest.advanceTimersByTime(15000);
    expect(states).toEqual(["unreachable"]);
    expect(image.getAttribute("src")).toBeNull();
  } finally {
    jest.useRealTimers();
  }
});

test("only loaded key frames refresh the picture, and stopping cancels its deadline", () => {
  jest.useFakeTimers();
  try {
    const states: FeedState[] = [];
    const image = document.createElement("img");
    const stop = playJpeg("video", image, (state) => states.push(state), { fps: 2, usb: false });
    const load = () => image.dispatchEvent(new Event("load"));
    FakeSocket.last.say(new ArrayBuffer(10));
    load();
    jest.advanceTimersByTime(8000);
    FakeSocket.last.say(new ArrayBuffer(10));
    load();
    jest.advanceTimersByTime(11999);
    expect(states.at(-1)).toBe("live");
    FakeSocket.last.say(new ArrayBuffer(10));
    jest.advanceTimersByTime(1);
    expect(states.at(-1)).toBe("waiting");
    expect(image.src).toBe("blob:camera");
    load();
    expect(states.at(-1)).toBe("live");
    stop();
    const count = states.length;
    load();
    jest.advanceTimersByTime(12000);
    expect(states).toHaveLength(count);
  } finally {
    jest.useRealTimers();
  }
});

test("capped Buddy3D uses the private route and preserves camera errors", () => {
  const image = document.createElement("img");
  const states: FeedState[] = [];
  const buddy = { printerId: "private", cameraId: "binding" };
  const start = () => playJpeg("local", image, (state) => states.push(state), { fps: 1, buddy, usb: false });
  start();
  expect(FakeSocket.last.url).toEndWith("/api/printers/prusa-connect/private/camera/binding/stream?fps=1");
  FakeSocket.last.say(new ArrayBuffer(10));
  expect(image.src).toBe("blob:camera");
  FakeSocket.last.say('{"error":"certificate"}');
  expect(image.getAttribute("src")).toBeNull();
  start();
  FakeSocket.last.say("malformed response");
  expect(states).toEqual(["certificate", "unreachable"]);
});

test("an unreadable relay response ends playback instead of waiting for a codec", () => {
  const states: FeedState[] = [];
  const stop = playStream("1", playedVideo(), (state) => states.push(state));
  FakeSocket.last.say("not JSON");
  expect(states).toEqual(["unplayable"]);
  stop();
});

test("a browser that cannot allocate a source buffer reports a playback failure", async () => {
  FakeMediaSource.full = true;
  const states: FeedState[] = [];
  const stop = playStream("1", playedVideo(), (state) => states.push(state));
  FakeSocket.last.say(JSON.stringify({ codec: "avc1.42C00A" }));
  await Promise.resolve();
  expect(states).toEqual(["unplayable"]);
  stop();
});

test("only the active buffer can fail the feed and an old playing event cannot revive it", async () => {
  const states: FeedState[] = [];
  const video = playedVideo();
  const stop = playStream("1", video, (state) => states.push(state));
  FakeSocket.last.say(JSON.stringify({ codec: "avc1.42C00A" }));
  await Promise.resolve();
  const old = FakeMediaSource.buffer;
  FakeSocket.last.say(JSON.stringify({ codec: "avc1.42C01F" }));
  await Promise.resolve();
  old.dispatchEvent(new Event("error"));
  expect(states).toEqual([]);
  FakeMediaSource.buffer.dispatchEvent(new Event("error"));
  video.dispatchEvent(new Event("playing"));
  FakeSocket.last.onclose?.();
  expect(states).toEqual(["unplayable"]);
  stop();
});
