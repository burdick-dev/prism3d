import { html, nothing } from "lit";
import type { SnapshotView } from "../../camera/snapshots";
import { cameraCertificateMessage, type FeedState, feedActive } from "../../camera/source";
import type { CameraPlayback } from "../../fleet-data/camera-fleet";
import type { Camera } from "../../fleet-data/printers";

const footers: Record<Camera["kind"], string> = {
  rtsp: "RTSP · through Prism3D · about a second behind",
  webrtc: "WebRTC · through Prism3D",
  mjpeg: "MJPEG · through Prism3D",
  usb: "USB camera · through Prism3D",
  snapshot: "JPEG snapshots · through Prism3D",
  unsupported: "Not shown yet",
};

export function cameraFooter(camera: Camera, kind: Camera["kind"], fps: number) {
  const label = camera.buddy ? "Buddy3D · Local RTSP through Prism3D" : footers[kind];
  const frames = kind === "rtsp" || kind === "webrtc" ? " · Key frames only" : "";
  return html`<p class="printers-camera-footer">${fps ? `${label}${frames} · Up to ${fps} fps` : label}</p>`;
}

function notShown(camera: Camera) {
  if (camera.shown.startsWith("rtsps:")) return "Prism3D can't show this kind of camera yet (RTSPS).";
  if (/\.m3u8$/i.test(camera.shown)) return "Prism3D can't show this kind of camera yet (HLS).";
  return "Prism3D can't show this camera's video format yet.";
}

function shownAs(state: FeedState, camera: Camera) {
  if (camera.kind === "usb" && !feedActive(state)) return "usb-unavailable";
  if (camera.kind === "snapshot" && (state === "unsupported" || state === "page")) return "not-jpeg";
  return state;
}

function messageFor(shown: ReturnType<typeof shownAs>, camera: Camera) {
  return {
    "usb-unavailable": "USB camera unavailable. Check that it’s connected to the Prism3D host, then try again.",
    "not-jpeg": "That address did not return a JPEG. Check the camera URL in Edit printer.",
    connecting: "Connecting to the camera…",
    live: null,
    waiting: null,
    unreachable: "The camera could not be reached.",
    unsupported: notShown(camera),
    unplayable: "This browser can't play the camera's video.",
    page: "That address is a web page, not a camera stream. Edit the printer and enter the camera's stream address.",
    liveview: "The printer turned the camera away. Turn on LAN Mode Liveview in the printer's network settings.",
    certificate: cameraCertificateMessage,
  }[shown];
}

function feedStatus(state: FeedState, camera: Camera, retry: () => void) {
  const shown = shownAs(state, camera);
  const message = messageFor(shown, camera);
  if (!message) return nothing;
  const canRetry =
    state !== "connecting" &&
    (camera.kind === "usb" || camera.kind === "snapshot" || (state !== "unsupported" && state !== "page"));
  return html`<div class="printers-camera-status" role=${state === "connecting" ? "status" : "alert"} data-state=${shown}>
    <p class="printers-camera-status-message">${message}</p>
    ${canRetry ? html`<button type="button" class="printers-camera-retry" @click=${retry}>Try again</button>` : nothing}
  </div>`;
}

export function livePlayback(camera: Camera, state: FeedState, liveBadge: boolean, retry: () => void) {
  return html`${feedStatus(state, camera, retry)}
    <div class="printers-camera-media-slot"></div>
    ${state === "waiting" ? html`<span class="printers-camera-snapshot-age" role="status">Waiting for a new frame…</span>` : nothing}
    ${state === "live" && camera.kind === "snapshot" ? html`<span class="printers-camera-snapshot-age">Snapshots · ~1 s</span>` : nothing}
    ${state === "live" && camera.kind !== "snapshot" && liveBadge ? html`<span class="printers-camera-live">Live</span>` : nothing}`;
}

const placeholders = {
  floating: "Playing in floating view",
  offline: "Printer offline",
  loading: "Loading camera preferences…",
  unavailable: "Camera preferences unavailable",
};

export function stillPlayback(
  playback: Exclude<CameraPlayback, "live">,
  snapshot: SnapshotView,
  name: string,
  play: () => void,
) {
  if (playback === "pause") {
    return html`<div class="printers-camera-placeholder">
      <button type="button" class="printers-camera-play-button" aria-label=${`Play camera, ${name}`} @click=${play}>
        <span class="printers-camera-play-icon" aria-hidden="true">▶</span>Feed paused · Play
      </button>
    </div>`;
  }
  if (playback !== "snapshot") {
    return html`<p class="printers-camera-placeholder" role="status" data-state=${playback}>${placeholders[playback]}</p>`;
  }
  return html`<figure class="printers-camera-snapshot" aria-label=${`Camera snapshot, ${name}`}>
    ${
      snapshot.state === "picture"
        ? html`
      <img class="printers-camera-media-frame" src=${snapshot.url} alt=${`Snapshot from ${name}`} draggable="false" />
      <figcaption class="printers-camera-snapshot-age">Snapshot · ${snapshot.age} s ago</figcaption>
    `
        : html`<p class="printers-camera-placeholder" role=${snapshot.state === "certificate" ? "alert" : "status"}
      data-state=${snapshot.state}>${snapshotMessages[snapshot.state]}</p>`
    }
  </figure>`;
}

const snapshotMessages = {
  certificate: cameraCertificateMessage,
  unavailable: "Snapshot unavailable",
  loading: "Getting a snapshot…",
};
