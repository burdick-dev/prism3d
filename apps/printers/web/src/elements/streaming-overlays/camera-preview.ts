import type { OverlayPrinter } from "../../settings/overlay-api";
import {
  type CameraBrowser,
  type CameraSocket,
  type CameraTimeout,
  cameraPicture,
  openCameraSocket,
  type Publish,
} from "./camera-media";
import { playCameraVideo } from "./camera-video";

function pictures(
  host: HTMLElement,
  url: URL,
  viaSocket: boolean,
  continuous: boolean,
  publish: Publish,
  browser: CameraBrowser,
) {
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
    if (viaSocket && !continuous) {
      browser.clearTimeout(deadline);
      deadline = browser.setTimeout(() => publish("waiting"), 12000);
    }
    publish("live");
  };
  image.onerror = fail;
  if (!viaSocket) {
    image.src = url.href;
    return close;
  }
  try {
    socket = openCameraSocket(browser, url);
    if (continuous) deadline = browser.setTimeout(fail, 12000);
    socket.onclose = socket.onerror = fail;
    socket.onmessage = ({ data }) => {
      if (!(data instanceof ArrayBuffer)) return fail();
      if (continuous) {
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
  let fallback: CameraTimeout | undefined;
  let stopFallback: (() => void) | undefined;
  publish("connecting");
  const report: Publish = (state) => {
    if ((state === "unreachable" || state === "unplayable") && camera.kind === "webrtc" && camera.mjpeg_fallback) {
      publish("connecting");
      fallback = browser.setTimeout(() => {
        stopFallback = pictures(host, endpoint(false), false, false, publish, browser);
      });
    } else {
      publish(state);
    }
  };
  const stop =
    h264 && !jpegSocket
      ? playCameraVideo(host, endpoint(true), report, browser)
      : pictures(host, endpoint(jpegSocket), jpegSocket, camera.kind === "usb", report, browser);
  return () => {
    browser.clearTimeout(fallback);
    stopFallback?.();
    stop();
  };
}
