import { type CameraBrowser, type CameraTimeout, openCameraSocket, type Publish } from "../../overlay/camera-browser";
import { playPictures } from "../../overlay/camera-pictures";
import { playVideo } from "../../overlay/camera-video";
import type { SharedCamera } from "./read";

type OverlayMedia = { readonly camera: SharedCamera; readonly token: string; readonly fps: number };

/** The shared decoders get only this grant's relay, never a fleet ID or a workshop diagnostic URL. */
export function playOverlay(
  host: HTMLElement,
  { camera, token, fps }: OverlayMedia,
  browser: CameraBrowser = globalThis,
) {
  const origin = (host.ownerDocument.location ?? window.location).origin;
  let fallback = false;
  let retry: CameraTimeout | undefined;
  let stop: () => void;

  function connect() {
    const url = new URL("/api/overlay/stream", origin);
    if (fps > 0) url.searchParams.set("fps", String(fps));
    if (fallback) url.searchParams.set("fallback", "true");
    const socket = openCameraSocket(browser, url);
    socket.onopen = () => socket.send(token);
    return socket;
  }

  function play() {
    const h264 = !fallback && (camera.kind === "rtsp" || camera.kind === "webrtc");
    if (h264 && !fps) {
      const video = host.ownerDocument.createElement("video");
      video.muted = video.autoplay = video.playsInline = true;
      video.setAttribute("aria-label", "Camera");
      video.className = "printers-overlay-picture";
      host.replaceChildren(video);
      stop = playVideo(video, connect, report, browser);
    } else {
      const image = host.ownerDocument.createElement("img");
      image.alt = "";
      image.className = "printers-overlay-picture";
      host.replaceChildren(image);
      stop = playPictures(image, { connect, mode: h264 ? "capped-jpeg" : "continuous-jpeg" }, report, browser);
    }
  }

  const report: Publish = (state) => {
    if (state !== "unreachable" && state !== "unplayable") return;
    host.replaceChildren();
    const alternative = !fallback && camera.mjpeg_fallback;
    if (alternative) fallback = true;
    // A decoder can fail synchronously before returning its cleanup.
    retry = browser.setTimeout(
      () => {
        stop();
        play();
      },
      alternative ? 0 : 3000,
    );
  };

  play();
  return () => {
    browser.clearTimeout(retry);
    stop();
    host.replaceChildren();
  };
}
