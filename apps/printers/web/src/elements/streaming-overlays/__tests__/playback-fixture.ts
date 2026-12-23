import { within } from "@testing-library/dom";
import type { Camera, OverlayPrinter } from "../../../settings/overlay-api";
import type { CameraBrowser, CameraTimeout, FrameState } from "../camera-media";
import { playCamera } from "../camera-preview";

class Socket {
  binaryType: BinaryType = "blob";
  closed = false;
  onmessage: ((event: MessageEvent<unknown>) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;

  constructor(readonly url: URL) {}

  receive(data: unknown) {
    this.onmessage?.(new MessageEvent("message", { data }));
  }

  drop() {
    this.onclose?.(new CloseEvent("close"));
  }

  close() {
    this.closed = true;
  }
}

class Buffer extends EventTarget {
  updating = false;
  nextError: Error | undefined;
  readonly frames: ArrayBuffer[] = [];
  readonly removed: [number, number][] = [];

  appendBuffer(frame: ArrayBuffer) {
    if (this.nextError) {
      const error = this.nextError;
      this.nextError = undefined;
      throw error;
    }
    this.frames.push(frame);
    this.updating = true;
  }

  remove(start: number, end: number) {
    this.removed.push([start, end]);
    this.updating = true;
  }

  finish() {
    this.updating = false;
    this.dispatchEvent(new Event("updateend"));
  }
}

class Media extends EventTarget {
  readonly buffer = new Buffer();
  mime: string | undefined;
  refuseBuffer = false;

  addSourceBuffer(mime: string) {
    if (this.refuseBuffer) throw new DOMException("Source buffer unavailable", "NotSupportedError");
    this.mime = mime;
    return this.buffer;
  }

  open() {
    this.dispatchEvent(new Event("sourceopen"));
  }
}

class Clock {
  private now = 0;
  private nextId = 0;
  private readonly tasks = new Map<number, { at: number; callback: () => void }>();

  setTimeout(callback: () => void, delay = 0) {
    const id = ++this.nextId;
    this.tasks.set(id, { at: this.now + delay, callback });
    return id;
  }

  clearTimeout(timeout?: CameraTimeout) {
    if (typeof timeout === "number") this.tasks.delete(timeout);
  }

  advance(elapsed: number) {
    const end = this.now + elapsed;
    for (;;) {
      const next = [...this.tasks].sort(([, a], [, b]) => a.at - b.at)[0];
      if (!next || next[1].at > end) break;
      const [id, task] = next;
      this.now = task.at;
      this.tasks.delete(id);
      task.callback();
    }
    this.now = end;
  }
}

const codec = "avc1.42E01E";
export const videoMime = 'video/mp4; codecs="avc1.42E01E"';
export const codecHello = JSON.stringify({ codec });

interface Options {
  readonly noMediaSource?: boolean;
  readonly preferManaged?: boolean;
  readonly failSocket?: boolean;
}

function fakeBrowser({ noMediaSource, preferManaged, failSocket }: Options) {
  const sockets: Socket[] = [];
  const media: Media[] = [];
  const clock = new Clock();
  const urls = new Map<string, Blob | MediaSource>();
  let sequence = 0;

  const makeSource = (managed: boolean) => {
    class Source extends Media {
      static isTypeSupported(mime: string) {
        return (!preferManaged || managed) && mime === videoMime;
      }

      constructor() {
        super();
        media.push(this);
      }
    }
    // The stand-in implements only the MediaSource and SourceBuffer members the preview uses.
    return Source as unknown as typeof MediaSource;
  };
  const browser: CameraBrowser = {
    WebSocket: class extends Socket {
      constructor(url: URL) {
        super(url);
        if (failSocket) throw new DOMException("Socket unavailable", "NetworkError");
        sockets.push(this);
      }
    },
    window: preferManaged ? { ManagedMediaSource: makeSource(true) } : {},
    ...(noMediaSource ? {} : { MediaSource: makeSource(false) }),
    URL: {
      createObjectURL(data) {
        const url = `blob:https://workshop.test/preview-${++sequence}`;
        urls.set(url, data);
        return url;
      },
      revokeObjectURL(url) {
        urls.delete(url);
      },
    },
    setTimeout: clock.setTimeout.bind(clock),
    clearTimeout: clock.clearTimeout.bind(clock),
  };
  return { browser, clock, media, sockets, urls };
}

export function preview(options: Options = {}) {
  // A detached surface; happy-dom does not load images and the media events are supplied by the tests.
  const host = document.createElement("div");
  const states: FrameState[] = [];
  const fake = fakeBrowser(options);
  const screen = within(host);
  return {
    ...fake,
    host,
    states,
    start(camera: Camera | null, fps = 0, camera_rotation?: number) {
      const printer: OverlayPrinter = {
        camera,
        ...(camera_rotation === undefined ? {} : { camera_rotation }),
        id: "a/b #1",
        name: "Fixture printer",
        model: { name: "Fixture model" },
      };
      return playCamera(
        host,
        printer,
        "https://workshop.test/ingress/printers/",
        fps,
        (state) => states.push(state),
        fake.browser,
      );
    },
    image() {
      return screen.getByRole<HTMLImageElement>("img", { name: "Live camera" });
    },
    video() {
      return screen.getByLabelText<HTMLVideoElement>("Live camera");
    },
    socket() {
      const socket = fake.sockets.at(-1);
      if (!socket) throw new Error("Expected a camera socket");
      return socket;
    },
    source() {
      const source = fake.media.at(-1);
      if (!source) throw new Error("Expected a camera MediaSource");
      return source;
    },
  };
}

export function setBuffered(video: HTMLVideoElement, start: number, end: number) {
  const buffered: TimeRanges = { length: 1, start: () => start, end: () => end };
  Object.defineProperty(video, "buffered", { configurable: true, value: buffered });
}
