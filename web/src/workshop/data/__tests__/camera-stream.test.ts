import { afterEach, beforeEach, expect, test } from "bun:test";
import { type FeedState, playStream } from "../camera-stream";

/** A browser WebSocket stand-in that the test speaks through. */
class FakeSocket {
  static last: FakeSocket;
  binaryType = "blob";
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  constructor() {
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
  static isTypeSupported() {
    return true;
  }
  constructor() {
    super();
    queueMicrotask(() => this.dispatchEvent(new Event("sourceopen")));
  }
  addSourceBuffer() {
    FakeMediaSource.buffer = new FakeBuffer();
    return FakeMediaSource.buffer;
  }
}

const scope = globalThis as unknown as Record<string, unknown>;
const saved = { WebSocket: scope.WebSocket, MediaSource: scope.MediaSource, objectUrl: URL.createObjectURL };

beforeEach(() => {
  scope.WebSocket = FakeSocket;
  scope.MediaSource = FakeMediaSource;
  URL.createObjectURL = () => "blob:camera";
});

afterEach(() => {
  scope.WebSocket = saved.WebSocket;
  scope.MediaSource = saved.MediaSource;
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
  expect(states).not.toContain("unplayable");
});
