export type FrameState = "connecting" | "live" | "waiting" | "unreachable" | "unplayable";
export type Publish = (state: FrameState) => void;

export type CameraSocket = Pick<WebSocket, "binaryType" | "close" | "onmessage" | "onerror" | "onclose">;
export type CameraTimeout = ReturnType<typeof setTimeout> | number;

export interface CameraBrowser {
  readonly WebSocket: new (url: URL) => CameraSocket;
  readonly window: object;
  readonly MediaSource?: typeof MediaSource;
  readonly URL: Pick<typeof URL, "createObjectURL" | "revokeObjectURL">;
  setTimeout(callback: () => void, delay?: number): CameraTimeout;
  clearTimeout(timeout?: CameraTimeout): void;
}

export function openCameraSocket(browser: CameraBrowser, url: URL) {
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  const socket = new browser.WebSocket(url);
  socket.binaryType = "arraybuffer";
  return socket;
}

export function cameraPicture(media: HTMLElement) {
  media.className = "printers-streaming-overlays-picture";
  return media;
}

function mediaSource(browser: CameraBrowser) {
  const managed = "ManagedMediaSource" in browser.window ? browser.window.ManagedMediaSource : undefined;
  return typeof managed === "function" && "isTypeSupported" in managed && typeof managed.isTypeSupported === "function"
    ? (managed as typeof MediaSource) // ManagedMediaSource implements the same API used by this player.
    : browser.MediaSource;
}

function keepUp(video: HTMLVideoElement, buffer: SourceBuffer) {
  const ranges = video.buffered;
  if (!ranges.length) return;
  const newest = ranges.end(ranges.length - 1);
  if (newest - video.currentTime > 2) video.currentTime = newest - 0.3;
  const oldest = ranges.start(0);
  if (video.currentTime - oldest > 30) buffer.remove(oldest, video.currentTime - 20);
}

function cameraCodec(data: unknown, start: (codec: string) => void, fail: Publish) {
  try {
    const { error, codec } = JSON.parse(String(data));
    if (error) fail("unreachable");
    else if (typeof codec === "string") start(codec);
  } catch {
    fail("unplayable");
  }
}

function videoSurface(host: HTMLElement) {
  const element = host.ownerDocument.createElement("video");
  element.muted = element.autoplay = element.playsInline = element.disableRemotePlayback = true;
  element.setAttribute("aria-label", "Live camera");
  host.replaceChildren(cameraPicture(element));
  return element;
}

function appendFrame(video: HTMLVideoElement, buffer: SourceBuffer, frames: ArrayBuffer[], fail: Publish) {
  const frame = frames.shift();
  if (!frame) return;
  try {
    buffer.appendBuffer(frame);
  } catch (error) {
    const earliest = video.buffered.length ? video.buffered.start(0) : video.currentTime;
    if (!(error instanceof DOMException) || error.name !== "QuotaExceededError" || video.currentTime - earliest <= 1) {
      fail("unplayable");
      return;
    }
    buffer.remove(earliest, video.currentTime - 1);
    frames.unshift(frame);
  }
}

function videoSource(
  video: HTMLVideoElement,
  Media: typeof MediaSource,
  isClosed: () => boolean,
  fail: Publish,
  urls: CameraBrowser["URL"],
) {
  let objectUrl: string | undefined;
  let buffer: SourceBuffer | undefined;
  const frames: ArrayBuffer[] = [];
  const release = () => {
    if (objectUrl) urls.revokeObjectURL(objectUrl);
  };
  const append = () => {
    if (!isClosed() && buffer && !buffer.updating) appendFrame(video, buffer, frames, fail);
  };
  const start = (codec: string) => {
    const mime = `video/mp4; codecs="${codec}"`;
    if (!Media.isTypeSupported(mime)) return fail("unplayable");
    frames.length = 0;
    buffer = undefined;
    release();
    const media = new Media();
    const current = urls.createObjectURL(media);
    video.src = objectUrl = current;
    media.addEventListener(
      "sourceopen",
      () => {
        if (isClosed() || current !== objectUrl) return;
        try {
          const opened = media.addSourceBuffer(mime);
          buffer = opened;
          opened.addEventListener("error", () => {
            if (buffer === opened) fail("unplayable");
          });
          opened.addEventListener("updateend", () => {
            if (isClosed() || buffer !== opened) return;
            keepUp(video, opened);
            append();
          });
          append();
        } catch {
          fail("unplayable");
        }
      },
      { once: true },
    );
  };
  return {
    release,
    receive(data: unknown) {
      if (data instanceof ArrayBuffer) {
        frames.push(data);
        append();
      } else {
        cameraCodec(data, start, fail);
      }
    },
  };
}

export function playCameraVideo(host: HTMLElement, url: URL, publish: Publish, browser: CameraBrowser) {
  const Media = mediaSource(browser);
  if (!Media) {
    publish("unplayable");
    return () => {};
  }
  const video = videoSurface(host);
  let socket: CameraSocket | undefined;
  let over = false;
  const source = videoSource(video, Media, () => over, fail, browser.URL);
  function close() {
    if (over) return;
    over = true;
    if (socket) {
      socket.onclose = socket.onmessage = socket.onerror = null;
      socket.close();
    }
    video.onerror = video.onplaying = null;
    video.removeAttribute("src");
    video.load();
    source.release();
    host.replaceChildren();
  }
  function fail(state: FrameState) {
    close();
    publish(state);
  }
  try {
    socket = openCameraSocket(browser, url);
    socket.onclose = socket.onerror = () => fail("unreachable");
    socket.onmessage = ({ data }) => source.receive(data);
    video.onplaying = () => publish("live");
    video.onerror = () => fail("unplayable");
  } catch {
    fail("unreachable");
  }
  return close;
}
