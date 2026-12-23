import { html, nothing } from "lit";
import { cameraLight, cameraTileAction, feedIcon } from "../../camera/controls";
import type { CameraScreen } from "../../camera/full-screen";
import type { FloatingPlacement } from "../../camera/placement";
import type { CameraAction, FeedLight } from "../../camera/types";
import type { CameraZoom } from "../../camera/zoom";
import type { CameraPlayback } from "../../fleet-data/camera-fleet";
import type { FleetPrinter } from "../../fleet-data/fleet-printer";
import { bambuControls } from "../../fleet-data/printers";

type Act = (action: CameraAction) => void;
type FullScreen = (event: MouseEvent) => void;

function iconButton(
  icon: Parameters<typeof feedIcon>[0],
  label: string,
  click: FullScreen,
  disabled = false,
  focusTarget?: CameraAction,
) {
  return html`<button type="button" class="printers-camera-feed-button" aria-label=${label} title=${label}
    data-camera-focus=${focusTarget ?? nothing} ?disabled=${disabled} @click=${click}>${feedIcon(icon)}</button>`;
}

function screenButton(screen: CameraScreen, toggle: FullScreen) {
  return html`<button type="button" class="printers-camera-feed-button" aria-label="Full screen"
    aria-pressed=${screen.full ? "true" : "false"} title=${screen.full ? "Exit full screen" : "Full screen"}
    @click=${toggle}>${feedIcon("full")}</button>`;
}

interface CardControls {
  readonly zoom: CameraZoom;
  readonly light: FeedLight;
  readonly screen: CameraScreen;
  readonly toggle: FullScreen;
  readonly canFloat: boolean;
  readonly canFill: boolean;
  readonly action: Act;
}

export function cardControls({ zoom, light, screen, toggle, canFloat, canFill, action }: CardControls) {
  return html`<div class="printers-camera-feed-controls">
    ${iconButton("zoomOut", "Zoom out", zoom.zoomOut, !zoom.canZoomOut)}
    <span class="printers-camera-zoom-level">${zoom.percent}%</span>
    ${iconButton("zoomIn", "Zoom in", zoom.zoomIn, !zoom.canZoomIn)}
    ${light || canFloat || canFill ? html`<i class="printers-camera-control-divider" aria-hidden="true"></i>` : nothing}
    ${cameraLight(light)}
    ${
      canFloat
        ? html`<button type="button" class="printers-camera-feed-button" aria-label="Float the camera"
      title="Float the camera" data-camera-focus="float" @click=${() => action("float")}>${feedIcon("float")}</button>`
        : nothing
    }
    ${canFill ? screenButton(screen, toggle) : nothing}
  </div>`;
}

interface TileControls {
  readonly printer: FleetPrinter;
  readonly playback: CameraPlayback;
  readonly screen: CameraScreen;
  readonly toggle: FullScreen;
  readonly canFloat: boolean;
  readonly action: Act;
}

const noFloat = new Set<CameraPlayback>(["offline", "loading", "unavailable"]);

function tileWindow({ printer, playback, screen, toggle, canFloat, action }: TileControls) {
  const { name } = printer;
  if (!canFloat || screen.full) {
    return cameraTileAction({
      icon: "full",
      label: `${screen.full ? "Exit full screen" : "Full screen"}, ${name}`,
      onClick: toggle,
      pressed: screen.full,
    });
  }
  const floating = playback === "floating";
  return cameraTileAction({
    icon: "float",
    label: `${floating ? "Return floating camera" : "Float camera"}, ${name}`,
    focusTarget: "float",
    pressed: floating,
    disabled: noFloat.has(playback) || printer.camera?.kind === "unsupported",
    onClick: () => action(floating ? "dock" : "float"),
  });
}

export function tileControls(input: TileControls) {
  const { printer, action } = input;
  const monitoring = !("snapshot" in printer) && bambuControls(printer) === "monitoring_only";
  return html`<div class="printers-camera-tile-actions">
    ${tileWindow(input)}
    ${cameraTileAction({
      icon: "card",
      label: `Show full card${monitoring ? " and controls" : ""}, ${printer.name}`,
      focusTarget: "show-card",
      onClick: () => action("show-card"),
    })}
    ${cameraTileAction({
      icon: "collapse",
      label: `Collapse camera, ${printer.name}`,
      focusTarget: "collapse",
      onClick: () => action("collapse"),
    })}
  </div>`;
}

export function floatingControls(input: {
  zoom: CameraZoom;
  canZoom: boolean;
  screen: CameraScreen;
  toggle: FullScreen;
  action: Act;
}) {
  return html`<div class="printers-camera-floating-controls">
    ${iconButton("zoomIn", "Zoom in", input.zoom.zoomIn, !input.canZoom || !input.zoom.canZoomIn)}
    ${screenButton(input.screen, input.toggle)}
    ${iconButton("close", "Close", () => input.action("dock"), false, "dock")}
  </div>`;
}

export function floatingHandle(placement: FloatingPlacement, mode: "move" | "resize") {
  return html`<button type="button" class=${`printers-camera-floating-handle printers-camera-floating-${mode}`}
    aria-label=${`${mode === "move" ? "Move" : "Resize"} floating camera`}
    aria-keyshortcuts="ArrowLeft ArrowRight ArrowUp ArrowDown"
    title=${mode === "move" ? "Use the arrow keys to move" : "Use Right or Down to enlarge, and Left or Up to shrink"}
    @pointerdown=${(event: PointerEvent) => placement.start(mode, event)}
    @pointermove=${placement.move} @pointerup=${placement.stop}
    @pointercancel=${placement.stop} @lostpointercapture=${placement.stop}
    @keydown=${(event: KeyboardEvent) => placement.key(mode, event)}></button>`;
}
