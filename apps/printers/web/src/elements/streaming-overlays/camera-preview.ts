import type { OverlayPrinter } from "../../settings/overlay-api";

type FrameState = "connecting" | "live" | "waiting" | "unreachable" | "unplayable";
type Publish = (state: FrameState) => void;

function open(url: URL) {
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  const socket = new WebSocket(url);
  socket.binaryType = "arraybuffer";
  return socket;
}

function configure(media: HTMLElement) {
  media.className = "printers-streaming-overlays-picture";
  return media;
}

function pictures(host: HTMLElement, url: URL, viaSocket: boolean, continuous: boolean, publish: Publish) {
  const image = host.ownerDocument.createElement("img");
  image.alt = "Live camera";
  configure(image);
  host.replaceChildren(image);
  let socket: WebSocket | undefined;
  let objectUrl: string | undefined;
  let deadline: ReturnType<typeof setTimeout> | undefined;
  const close = () => {
    clearTimeout(deadline);
    if (socket) {
      socket.onmessage = socket.onclose = socket.onerror = null;
      socket.close();
    }
    image.onload = image.onerror = null;
    image.removeAttribute("src");
    if (objectUrl) URL.revokeObjectURL(objectUrl);
    host.replaceChildren();
  };
  const fail = () => {
    close();
    publish("unreachable");
  };
  image.onload = () => {
    if (viaSocket && !continuous) {
      clearTimeout(deadline);
      deadline = setTimeout(() => publish("waiting"), 12000);
    }
    publish("live");
  };
  image.onerror = fail;
  if (!viaSocket) {
    image.src = url.href;
    return close;
  }
  try {
    socket = open(url);
    if (continuous) deadline = setTimeout(fail, 12000);
    socket.onclose = socket.onerror = fail;
    socket.onmessage = ({ data }) => {
      if (!(data instanceof ArrayBuffer)) return fail();
      if (continuous) {
        clearTimeout(deadline);
        deadline = setTimeout(fail, 12000);
      }
      if (objectUrl) URL.revokeObjectURL(objectUrl);
      objectUrl = URL.createObjectURL(new Blob([data], { type: "image/jpeg" }));
      image.src = objectUrl;
    };
  } catch {
    fail();
  }
  return close;
}

function mediaSource() {
  const managed = "ManagedMediaSource" in window ? window.ManagedMediaSource : undefined;
  return typeof managed === "function" && "isTypeSupported" in managed && typeof managed.isTypeSupported === "function"
    ? (managed as typeof MediaSource)
    : globalThis.MediaSource;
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
  host.replaceChildren(configure(element));
  return element;
}

function video(host: HTMLElement, url: URL, publish: Publish) {
  const Media = mediaSource();
  if (!Media) {
    publish("unplayable");
    return () => {};
  }
  const video = videoSurface(host);
  let socket: WebSocket | undefined;
  let objectUrl: string | undefined;
  let buffer: SourceBuffer | undefined;
  let over = false;
  const frames: ArrayBuffer[] = [];
  const close = () => {
    if (over) return;
    over = true;
    if (socket) {
      socket.onclose = socket.onmessage = socket.onerror = null;
      socket.close();
    }
    video.onerror = video.onplaying = null;
    video.removeAttribute("src");
    video.load();
    if (objectUrl) URL.revokeObjectURL(objectUrl);
    host.replaceChildren();
  };
  const fail = (state: FrameState) => {
    close();
    publish(state);
  };
  const append = () => {
    if (over || !buffer || buffer.updating) return;
    const frame = frames.shift();
    if (!frame) return;
    try {
      buffer.appendBuffer(frame);
    } catch (error) {
      const earliest = video.buffered.length ? video.buffered.start(0) : video.currentTime;
      if (
        !(error instanceof DOMException) ||
        error.name !== "QuotaExceededError" ||
        video.currentTime - earliest <= 1
      ) {
        fail("unplayable");
        return;
      }
      buffer.remove(earliest, video.currentTime - 1);
      frames.unshift(frame);
    }
  };
  const start = (codec: string) => {
    const mime = `video/mp4; codecs="${codec}"`;
    if (!Media.isTypeSupported(mime)) return fail("unplayable");
    frames.length = 0;
    buffer = undefined;
    if (objectUrl) URL.revokeObjectURL(objectUrl);
    const media = new Media();
    const current = URL.createObjectURL(media);
    video.src = objectUrl = current;
    media.addEventListener(
      "sourceopen",
      () => {
        if (over || current !== objectUrl) return;
        try {
          const opened = media.addSourceBuffer(mime);
          buffer = opened;
          opened.addEventListener("error", () => {
            if (buffer === opened) fail("unplayable");
          });
          opened.addEventListener("updateend", () => {
            if (over || buffer !== opened) return;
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
  try {
    socket = open(url);
    socket.onclose = socket.onerror = () => fail("unreachable");
    socket.onmessage = ({ data }) => {
      if (data instanceof ArrayBuffer) {
        frames.push(data);
        append();
      } else {
        cameraCodec(data, start, fail);
      }
    };
    video.onplaying = () => publish("live");
    video.onerror = () => fail("unplayable");
  } catch {
    fail("unreachable");
  }
  return close;
}

/** Use the workshop camera relay only when the user opts in to a preview, never the OBS bearer URL. */
export function playCamera(
  host: HTMLElement,
  { camera, camera_rotation, id }: OverlayPrinter,
  apiBase: string,
  fps: number,
  publish: Publish,
) {
  if (!camera || camera.buddy || camera.kind === "unsupported") return () => {};
  const h264 = camera.kind === "rtsp" || camera.kind === "webrtc";
  const jpegSocket = camera.kind === "usb" || (h264 && fps > 0);
  const endpoint = (stream: boolean) => {
    const path = `${apiBase}${encodeURIComponent(id)}/camera/${stream ? "stream" : "mjpeg"}`;
    const url = new URL(path, host.ownerDocument.baseURI);
    if (fps > 0 && camera.kind !== "snapshot") url.searchParams.set("fps", String(fps));
    return url;
  };
  const rotation = camera_rotation ?? camera.orientation?.rotation ?? 0;
  const sideways = rotation % 180 !== 0;
  host.style.setProperty(
    "--overlay-camera-rotate",
    `rotate(${rotation}deg) scale(${camera.orientation?.flip_horizontal ? -1 : 1}, ${camera.orientation?.flip_vertical ? -1 : 1})`,
  );
  host.style.setProperty("--overlay-camera-width", sideways ? "100cqh" : "100%");
  host.style.setProperty("--overlay-camera-height", sideways ? "100cqw" : "100%");
  let fallback: ReturnType<typeof setTimeout> | undefined;
  let stopFallback: (() => void) | undefined;
  publish("connecting");
  const report: Publish = (state) => {
    if ((state === "unreachable" || state === "unplayable") && camera.kind === "webrtc" && camera.mjpeg_fallback) {
      publish("connecting");
      fallback = setTimeout(() => {
        stopFallback = pictures(host, endpoint(false), false, false, publish);
      });
    } else {
      publish(state);
    }
  };
  const stop =
    h264 && !jpegSocket
      ? video(host, endpoint(true), report)
      : pictures(host, endpoint(jpegSocket), jpegSocket, camera.kind === "usb", report);
  return () => {
    clearTimeout(fallback);
    stopFallback?.();
    stop();
  };
}
