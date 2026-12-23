import type { CameraBrowser, CameraTimeout } from "../camera-browser";

class Socket {
  binaryType: BinaryType = "blob";
  closed = false;
  readonly sent: string[] = [];
  onmessage: ((event: MessageEvent<unknown>) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;
  onopen: ((event: Event) => void) | null = null;

  constructor(readonly url: URL) {}

  send(text: string) {
    this.sent.push(text);
  }

  upgrade() {
    this.onopen?.(new Event("open"));
  }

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

export interface Options {
  readonly noMediaSource?: boolean;
  readonly preferManaged?: boolean;
  readonly failSocket?: boolean;
  readonly failAt?: number;
}

export function fakeBrowser({ noMediaSource, preferManaged, failSocket, failAt }: Options = {}) {
  const sockets: Socket[] = [];
  const media: Media[] = [];
  const clock = new Clock();
  const urls = new Map<string, unknown>();
  let sequence = 0;
  let attempts = 0;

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
    // The stand-in implements only the MediaSource and SourceBuffer members the player uses.
    return Source as unknown as typeof MediaSource;
  };
  const browser: CameraBrowser = {
    WebSocket: class extends Socket {
      constructor(url: URL) {
        super(url);
        if (failSocket || ++attempts === failAt) throw new DOMException("Socket unavailable", "NetworkError");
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

export function setBuffered(video: HTMLVideoElement, start: number, end: number) {
  const buffered: TimeRanges = { length: 1, start: () => start, end: () => end };
  Object.defineProperty(video, "buffered", { configurable: true, value: buffered });
}
