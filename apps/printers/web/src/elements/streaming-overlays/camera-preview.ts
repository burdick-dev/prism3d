import {
  type CameraBrowser,
  type CameraTimeout,
  type FrameState,
  openCameraSocket,
  orientCamera,
  type Publish,
} from "../../overlay/camera-browser";
import { playPictures } from "../../overlay/camera-pictures";
import { playVideo } from "../../overlay/camera-video";
import type { Camera, OverlayPrinter } from "../../settings/overlay-api";

function previewMode(kind: Camera["kind"], fps: number) {
  if (kind === "rtsp" || kind === "webrtc") return fps > 0 ? "capped-jpeg" : "fmp4";
  return kind === "usb" ? "continuous-jpeg" : "mjpeg";
}

function canFallback(camera: Camera, state: FrameState) {
  return (state === "unreachable" || state === "unplayable") && camera.kind === "webrtc" && camera.mjpeg_fallback;
}

function mountPicture(host: HTMLElement) {
  const image = host.ownerDocument.createElement("img");
  image.alt = "Live camera";
  image.className = "printers-streaming-overlays-picture";
  host.replaceChildren(image);
  return image;
}

function mountVideo(host: HTMLElement) {
  const video = host.ownerDocument.createElement("video");
  video.muted = video.autoplay = video.playsInline = true;
  video.setAttribute("aria-label", "Live camera");
  video.className = "printers-streaming-overlays-picture";
  host.replaceChildren(video);
  return video;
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
  const reportFallback: Publish = (state) => {
    if (state === "unreachable" || state === "unplayable") host.replaceChildren();
    publish(state);
  };
  const report: Publish = (state) => {
    if (!canFallback(camera, state)) return reportFallback(state);
    host.replaceChildren();
    publish("connecting");
    fallback = browser.setTimeout(() => {
      stopFallback = playPictures(mountPicture(host), { url: endpoint(false) }, reportFallback, browser);
    });
  };
  const connect = () => openCameraSocket(browser, endpoint(true));
  const stop =
    mode === "fmp4"
      ? playVideo(mountVideo(host), connect, report, browser)
      : playPictures(
          mountPicture(host),
          mode === "mjpeg" ? { url: endpoint(false) } : { connect, mode },
          report,
          browser,
        );
  return () => {
    browser.clearTimeout(fallback);
    stopFallback?.();
    stop();
    host.replaceChildren();
  };
}
