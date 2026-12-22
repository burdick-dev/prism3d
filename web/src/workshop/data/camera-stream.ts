/**
 * Plays RTSP and WebRTC cameras relayed by Prism3D as fragmented MP4 over a WebSocket: first the codec
 * as JSON text, then the init segment and one fragment per frame as binary messages. The video is
 * kept close to live by jumping ahead when it falls behind.
 */

import type { Camera } from "./printers";

/** `page`: the address is a web page with no stream Prism3D could find beside it. */
export type FeedState =
  | "connecting"
  | "live"
  | "waiting"
  | "unreachable"
  | "unsupported"
  | "unplayable"
  | "page"
  | "liveview"
  | "certificate";

/** Waiting for a fresh key frame keeps the current playback attempt and its controls. */
export function feedActive(state: FeedState) {
  return state === "connecting" || state === "live" || state === "waiting";
}

export const cameraCertificateMessage =
  "The camera certificate could not be verified. Check the printer's address and serial in Edit printer.";

const cameraFailures = ["unsupported", "page", "liveview", "certificate"] as const;

/** Only server failure codes can become feed states, never a client state such as "live". */
export function failedAs(code: string | undefined): FeedState {
  return cameraFailures.find((failure) => failure === code) ?? "unreachable";
}

/** Why printer `printerId`'s camera last failed, for an image, which cannot say. */
export async function cameraFailure(printerId: string): Promise<FeedState> {
  try {
    const response = await fetch(`/api/printers/${encodeURIComponent(printerId)}/camera/failure`);
    if (response.status !== 200) return "unreachable";
    const body = (await response.json()) as { error?: string };
    return failedAs(body.error);
  } catch {
    return "unreachable";
  }
}

/** How far behind the newest frame the video may fall before it jumps ahead, in seconds. */
const MOST_BEHIND = 2;
/** How much played video is kept before it is dropped, in seconds. */
const KEPT = 20;

type SourceClass = { new (): MediaSource; isTypeSupported(type: string): boolean };

/** Safari on iOS has only `ManagedMediaSource`. */
function mediaSource(): SourceClass | undefined {
  // TypeScript's DOM types do not name `ManagedMediaSource`, and declare `MediaSource` as always there.
  const managed: unknown = "ManagedMediaSource" in window ? window.ManagedMediaSource : undefined;
  if (isSourceClass(managed)) return managed;
  return "MediaSource" in window ? window.MediaSource : undefined;
}

function isSourceClass(value: unknown): value is SourceClass {
  return typeof value === "function" && "isTypeSupported" in value && typeof value.isTypeSupported === "function";
}

export function cameraPath(printerId: string, buddy?: Camera["buddy"]) {
  if (buddy) {
    return `/api/printers/prusa-connect/${encodeURIComponent(buddy.printerId)}/camera/${encodeURIComponent(buddy.cameraId)}`;
  }
  return `/api/printers/${encodeURIComponent(printerId)}/camera`;
}

export function rateQuery(fps: number) {
  return fps > 0 ? `?fps=${fps}` : "";
}

export function streamUrl(printerId: string, buddy?: Camera["buddy"], fps = 0) {
  const scheme = window.location.protocol === "https:" ? "wss" : "ws";
  return `${scheme}://${window.location.host}${cameraPath(printerId, buddy)}/stream${rateQuery(fps)}`;
}

/** Drops video already played, keeping a second; says whether there was any to drop. */
function makeRoom(video: HTMLVideoElement, buffer: SourceBuffer) {
  const ranges = video.buffered;
  if (ranges.length === 0 || video.currentTime - ranges.start(0) <= 1) return false;
  buffer.remove(ranges.start(0), video.currentTime - 1);
  return true;
}

/** Jumps ahead when the video lags, and drops what was played long ago. */
function keepUp(video: HTMLVideoElement, buffer: SourceBuffer) {
  const ranges = video.buffered;
  if (ranges.length === 0) return;
  const newest = ranges.end(ranges.length - 1);
  if (newest - video.currentTime > MOST_BEHIND) video.currentTime = newest - 0.3;
  const oldest = ranges.start(0);
  if (video.currentTime - oldest > KEPT * 1.5) buffer.remove(oldest, video.currentTime - KEPT);
}

export function openSocket(printerId: string, buddy?: Camera["buddy"], fps = 0) {
  try {
    const socket = new WebSocket(streamUrl(printerId, buddy, fps));
    socket.binaryType = "arraybuffer";
    return socket;
  } catch {
    return null;
  }
}

/** Plays printer `printerId`'s camera in `video`, saying how it goes. Returns what stops it. */
export function playStream(
  printerId: string,
  video: HTMLVideoElement,
  onState: (state: FeedState) => void,
  buddy?: Camera["buddy"],
) {
  return playVideo(() => openSocket(printerId, buddy), video, onState);
}

/** The OBS source authenticates a different socket but plays the same fMP4. */
export function playVideo(
  connect: () => WebSocket | null,
  video: HTMLVideoElement,
  onState: (state: FeedState) => void,
) {
  const Source = mediaSource();
  const socket = Source && connect();
  if (!Source || !socket) {
    onState("unplayable");
    return () => {};
  }
  const queue: ArrayBuffer[] = [];
  let buffer: SourceBuffer | null = null;
  let objectUrl: string | null = null;
  let over = false;

  const fail = (state: FeedState) => {
    if (over) return;
    over = true;
    onState(state);
    socket.close();
  };

  const unplayable = () => fail("unplayable");

  function append() {
    if (!buffer || buffer.updating || queue.length === 0) return;
    const piece = queue.shift() as ArrayBuffer;
    try {
      buffer.appendBuffer(piece);
    } catch (error) {
      // A full buffer makes room by dropping what was played, then takes the piece again.
      if ((error as DOMException).name !== "QuotaExceededError" || !makeRoom(video, buffer)) return unplayable();
      queue.unshift(piece);
    }
  }

  function openBuffer(source: MediaSource, type: string) {
    let opened: SourceBuffer;
    try {
      opened = source.addSourceBuffer(type);
    } catch {
      return unplayable();
    }
    opened.addEventListener("error", () => {
      if (buffer === opened) unplayable();
    });
    opened.addEventListener("updateend", () => {
      if (over || buffer !== opened) return;
      keepUp(video, opened);
      append();
    });
    buffer = opened;
    append();
  }

  /** Starts, or restarts after the camera's settings change, a source for `codec`. */
  function start(codec: string) {
    const type = `video/mp4; codecs="${codec}"`;
    if (!Source?.isTypeSupported(type)) return fail("unplayable");
    queue.length = 0;
    buffer = null;
    if (objectUrl) URL.revokeObjectURL(objectUrl);
    const source = new Source();
    const url = URL.createObjectURL(source);
    objectUrl = url;
    // Needed for ManagedMediaSource; harmless for MediaSource.
    video.disableRemotePlayback = true;
    video.src = objectUrl;
    source.addEventListener(
      "sourceopen",
      () => {
        if (over || url !== objectUrl) return;
        openBuffer(source, type);
      },
      { once: true },
    );
  }

  socket.onmessage = (event: MessageEvent) => {
    if (over) return;
    if (typeof event.data !== "string") {
      queue.push(event.data as ArrayBuffer);
      return append();
    }
    try {
      const message = JSON.parse(event.data) as { codec?: string; error?: string };
      if (message.error) return fail(failedAs(message.error));
      if (message.codec) start(message.codec);
    } catch {
      unplayable();
    }
  };
  socket.onclose = () => fail("unreachable");
  const playing = () => {
    if (!over) onState("live");
  };
  video.addEventListener("playing", playing);
  video.addEventListener("error", unplayable);

  return () => {
    over = true;
    socket.onclose = null;
    socket.onmessage = null;
    socket.close();
    video.removeEventListener("playing", playing);
    video.removeEventListener("error", unplayable);
    video.removeAttribute("src");
    video.load();
    if (objectUrl) URL.revokeObjectURL(objectUrl);
  };
}
