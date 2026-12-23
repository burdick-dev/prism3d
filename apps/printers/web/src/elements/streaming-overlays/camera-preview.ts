import type { Camera, OverlayPrinter } from "../../settings/overlay-api";
import {
  type CameraBrowser,
  type CameraSocket,
  type CameraTimeout,
  cameraPicture,
  type FrameState,
  openCameraSocket,
  type Publish,
  playCameraVideo,
} from "./camera-video";

type PictureMode = "mjpeg" | "capped-jpeg" | "continuous-jpeg";

function pictures(host: HTMLElement, url: URL, mode: PictureMode, publish: Publish, browser: CameraBrowser) {
  const image = host.ownerDocument.createElement("img");
  image.alt = "Live camera";
  cameraPicture(image);
  host.replaceChildren(image);
  let socket: CameraSocket | undefined;
  let objectUrl: string | undefined;
  let deadline: CameraTimeout | undefined;
  const close = () => {
    browser.clearTimeout(deadline);
    if (socket) {
      socket.onmessage = socket.onclose = socket.onerror = null;
      socket.close();
    }
    image.onload = image.onerror = null;
    image.removeAttribute("src");
    if (objectUrl) browser.URL.revokeObjectURL(objectUrl);
    host.replaceChildren();
  };
  const fail = () => {
    close();
    publish("unreachable");
  };
  image.onload = () => {
    if (mode === "capped-jpeg") {
      browser.clearTimeout(deadline);
      deadline = browser.setTimeout(() => publish("waiting"), 12000);
    }
    publish("live");
  };
  image.onerror = fail;
  if (mode === "mjpeg") {
    image.src = url.href;
    return close;
  }
  try {
    socket = openCameraSocket(browser, url);
    if (mode === "continuous-jpeg") deadline = browser.setTimeout(fail, 12000);
    socket.onclose = socket.onerror = fail;
    socket.onmessage = ({ data }) => {
      if (!(data instanceof ArrayBuffer)) return fail();
      if (mode === "continuous-jpeg") {
        browser.clearTimeout(deadline);
        deadline = browser.setTimeout(fail, 12000);
      }
      if (objectUrl) browser.URL.revokeObjectURL(objectUrl);
      objectUrl = browser.URL.createObjectURL(new Blob([data], { type: "image/jpeg" }));
      image.src = objectUrl;
    };
  } catch {
    fail();
  }
  return close;
}

function previewMode(kind: Camera["kind"], fps: number): PictureMode | "fmp4" {
  if (kind === "rtsp" || kind === "webrtc") return fps > 0 ? "capped-jpeg" : "fmp4";
  return kind === "usb" ? "continuous-jpeg" : "mjpeg";
}

function canFallback(camera: Camera, state: FrameState) {
  return (state === "unreachable" || state === "unplayable") && camera.kind === "webrtc" && camera.mjpeg_fallback;
}

function orientCamera(host: HTMLElement, orientation: Camera["orientation"], override?: number) {
  const rotation = override ?? orientation?.rotation ?? 0;
  const sideways = rotation % 180 !== 0;
  host.style.setProperty(
    "--overlay-camera-rotate",
    `rotate(${rotation}deg) scale(${orientation?.flip_horizontal ? -1 : 1}, ${orientation?.flip_vertical ? -1 : 1})`,
  );
  host.style.setProperty("--overlay-camera-width", sideways ? "100cqh" : "100%");
  host.style.setProperty("--overlay-camera-height", sideways ? "100cqw" : "100%");
}

/** Use the workshop camera relay only when the user opts in to a preview, never the OBS bearer URL. */
export function playCamera(
  host: HTMLElement,
  { camera, camera_rotation, id }: OverlayPrinter,
  apiBase: string,
  fps: number,
  publish: Publish,
  browser: CameraBrowser = globalThis,
) {
  if (!camera || camera.buddy || camera.kind === "unsupported") return () => {};
  const mode = previewMode(camera.kind, fps);
  const endpoint = (stream: boolean) => {
    const path = `${apiBase}${encodeURIComponent(id)}/camera/${stream ? "stream" : "mjpeg"}`;
    const url = new URL(path, host.ownerDocument.baseURI);
    if (fps > 0 && camera.kind !== "snapshot") url.searchParams.set("fps", String(fps));
    return url;
  };
  orientCamera(host, camera.orientation, camera_rotation);
  let fallback: CameraTimeout | undefined;
  let stopFallback: (() => void) | undefined;
  publish("connecting");
  const report: Publish = (state) => {
    if (!canFallback(camera, state)) return publish(state);
    publish("connecting");
    fallback = browser.setTimeout(() => {
      stopFallback = pictures(host, endpoint(false), "mjpeg", publish, browser);
    });
  };
  const url = endpoint(mode !== "mjpeg");
  const stop =
    mode === "fmp4" ? playCameraVideo(host, url, report, browser) : pictures(host, url, mode, report, browser);
  return () => {
    browser.clearTimeout(fallback);
    stopFallback?.();
    stop();
  };
}
