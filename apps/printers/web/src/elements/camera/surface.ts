import { html, nothing } from "lit";
import type { CameraScreen } from "../../camera/full-screen";
import type { FloatingPlacement } from "../../camera/placement";
import type { CameraMedia } from "../../camera/playback";
import { cameraLayout, feedActive } from "../../camera/source";
import type { CameraAction, CameraPresentation, FeedLight } from "../../camera/types";
import type { CameraZoom } from "../../camera/zoom";
import type { CameraPlayback } from "../../fleet-data/camera-fleet";
import type { FleetPrinter } from "../../fleet-data/fleet-printer";
import type { Camera } from "../../fleet-data/printers";
import { cardControls, floatingControls, floatingHandle, tileControls } from "./chrome";
import { cameraFooter, livePlayback, stillPlayback } from "./media";
import { cameraIdentity, cameraPrintOverlay } from "./overlays";

interface Surface {
  readonly camera: Camera;
  readonly printer: FleetPrinter | undefined;
  readonly name: string;
  readonly presentation: CameraPresentation;
  readonly playback: CameraPlayback;
  readonly fps: number | null;
  readonly media: CameraMedia;
  readonly screen: CameraScreen;
  readonly placement: FloatingPlacement;
  readonly zoom: CameraZoom;
  readonly light: FeedLight;
  readonly canFloat: boolean;
  readonly canFill: boolean;
  readonly action: (action: CameraAction) => void;
  readonly toggle: (event: MouseEvent) => void;
}

function chrome(input: Surface) {
  const { presentation, printer, light, action, zoom, screen, toggle, placement, playback, media, fps, camera } = input;
  const active = playback === "live" && fps !== null && camera.kind !== "unsupported" && feedActive(media.state);
  if (presentation === "tile" && printer) {
    return html`${cameraIdentity(printer, () => action("show-card"))}${tileControls({ ...input, printer })}
      ${cameraPrintOverlay(printer, light)}`;
  }
  if (presentation === "floating") {
    return html`${floatingHandle(placement, "move")}${printer ? cameraIdentity(printer) : nothing}
      ${floatingControls({ zoom, screen, toggle, canZoom: active, action })}
      ${printer ? cameraPrintOverlay(printer, light) : nothing}${floatingHandle(placement, "resize")}`;
  }
  return presentation === "card" && active ? cardControls(input) : nothing;
}

function mediaView({ camera, playback, media, name, action, fps, presentation }: Surface) {
  if (playback !== "live") return stillPlayback(playback, media.snapshot, name, () => action("play"));
  if (fps === null) return html`<p class="printers-camera-placeholder" role="status">Waiting for camera settings…</p>`;
  const state = camera.kind === "unsupported" ? "unsupported" : media.state;
  return livePlayback(camera, state, presentation === "card", () => media.retry());
}

function cameraSurface(input: Surface) {
  const { camera, playback, media, presentation, fps } = input;
  const zoom = presentation === "card" || presentation === "floating" ? input.zoom : undefined;
  const connecting =
    playback === "live" && media.state === "connecting" && camera.kind !== "unsupported" && fps !== null;
  const style = Object.entries({
    ...cameraLayout(camera.orientation),
    "--camera-zoom": zoom?.transform ?? "translate(0, 0)",
  })
    .map(([key, value]) => `${key}:${value}`)
    .join(";");
  return html`<div class="printers-camera-feed" style=${style} ?data-oriented=${camera.orientation !== undefined}
    aria-busy=${connecting ? "true" : "false"}
    @wheel=${zoom?.wheel} @pointerdown=${zoom?.start} @pointermove=${zoom?.move}
    @pointerup=${zoom?.stop} @pointercancel=${zoom?.stop} @lostpointercapture=${zoom?.stop}>
    ${mediaView(input)}
    ${chrome(input)}
  </div>`;
}

export function cameraPresentation(input: Surface) {
  const { presentation, name, camera, media, playback, fps, placement } = input;
  const feed = cameraSurface(input);
  if (presentation === "tile") return html`<article class="printers-camera-tile" aria-label=${name}>${feed}</article>`;
  if (presentation === "floating") {
    return html`<section class="printers-camera-floating" style=${placement.style}
      aria-label=${`${name} camera`}>${feed}</section>`;
  }
  if (presentation === "preview")
    return html`${feed}
    ${playback === "live" && fps !== null ? cameraFooter(camera, media.kind ?? camera.kind, fps) : nothing}`;
  return html`<section class="printers-camera-card" aria-label=${`${name} camera`}>
    <h3 class="printers-camera-heading">Camera</h3>${feed}
    ${playback === "live" && fps !== null ? cameraFooter(camera, media.kind ?? camera.kind, fps) : nothing}
  </section>`;
}
