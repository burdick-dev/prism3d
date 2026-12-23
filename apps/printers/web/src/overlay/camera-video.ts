import {
  type CameraBrowser,
  type CameraSocket,
  closeCameraSocket,
  type Publish,
  type RelayFailure,
  relayMessage,
} from "./camera-browser";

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

function cameraCodec<Failure extends string>(
  data: unknown,
  start: (codec: string) => void,
  fail: Publish<Failure>,
  failure: RelayFailure<Failure> | undefined,
) {
  const message = relayMessage(data);
  if (!message) return fail("unplayable");
  const { error, codec } = message;
  if (typeof error === "string" && error) return fail(failure?.(error) ?? "unreachable");
  try {
    if (typeof codec === "string") start(codec);
  } catch {
    fail("unplayable");
  }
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

function videoSource<Failure extends string>(
  video: HTMLVideoElement,
  Media: typeof MediaSource,
  isClosed: () => boolean,
  fail: Publish<Failure>,
  urls: CameraBrowser["URL"],
  failure: RelayFailure<Failure> | undefined,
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
        cameraCodec(data, start, fail, failure);
      }
    },
  };
}

/** Play fMP4 from either relay, without owning the caller's media surface or credentials. */
export function playVideo<Failure extends string = never>(
  video: HTMLVideoElement,
  connect: () => CameraSocket,
  publish: Publish<Failure>,
  browser: CameraBrowser = globalThis,
  failure?: RelayFailure<Failure>,
) {
  const Media = mediaSource(browser);
  if (!Media) {
    publish("unplayable");
    return () => {};
  }
  video.disableRemotePlayback = true;
  let socket: CameraSocket | undefined;
  let over = false;
  const source = videoSource(video, Media, () => over, fail, browser.URL, failure);
  const playing = () => publish("live");
  const error = () => fail("unplayable");
  function close() {
    if (over) return;
    over = true;
    if (socket) closeCameraSocket(socket);
    video.removeEventListener("error", error);
    video.removeEventListener("playing", playing);
    video.removeAttribute("src");
    video.load();
    source.release();
  }
  function fail(state: Parameters<typeof publish>[0]) {
    if (over) return;
    close();
    publish(state);
  }
  try {
    socket = connect();
    socket.onclose = socket.onerror = () => fail("unreachable");
    socket.onmessage = ({ data }) => source.receive(data);
    video.addEventListener("playing", playing);
    video.addEventListener("error", error);
  } catch {
    fail("unreachable");
  }
  return close;
}
