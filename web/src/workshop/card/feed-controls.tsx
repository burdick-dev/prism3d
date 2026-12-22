import type { RefObject } from "react";
import { useCanFloatCamera } from "../cameras/camera-viewport";
import { useFullScreen } from "../cameras/full-screen";
import { availableControls, type Control, type Printer } from "../data/printers";
import { LightAction } from "./light-action";

/** The chamber light as the feed shows it; `null` when Prism3D can't switch it. */
export type FeedLight = { on: boolean; disabled?: boolean; onToggle: () => void } | null;

export function feedLight(printer: Printer, onControl?: (control: Control) => void): FeedLight {
  const controls = availableControls(printer);
  if (!onControl || !controls.light) return null;
  const on = printer.light_on === true;
  return { on, disabled: controls.monitoring, onToggle: () => onControl(on ? "light_off" : "light_on") };
}

const paths = {
  zoomOut: "M5 7h4M10.5 10.5 14 14",
  zoomIn: "M5 7h4M7 5v4M10.5 10.5 14 14",
  float:
    "M3.5 3h9A1.5 1.5 0 0 1 14 4.5v7a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5v-7A1.5 1.5 0 0 1 3.5 3zM8.5 8h3.5v3.5H8.5z",
  fullScreen: "M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10",
  close: "M4 4l8 8m0-8-8 8",
};

export function FeedIcon({ icon }: { icon: keyof typeof paths }) {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
      {icon === "zoomIn" || icon === "zoomOut" ? <circle cx="7" cy="7" r="4.5" /> : null}
      <path d={paths[icon]} />
    </svg>
  );
}

/**
 * The buttons over a feed (Figma frame 26): zoom, the light, the floating viewer, and full screen.
 * Escape leaves full screen, as the browser does.
 */
export function FeedControls({
  zoom,
  light,
  onFloat,
  feed,
}: {
  zoom: { scale: number; zoomIn: () => void; zoomOut: () => void; canZoomIn: boolean; canZoomOut: boolean };
  light: FeedLight;
  onFloat?: (() => void) | undefined;
  feed: RefObject<HTMLElement | null>;
}) {
  const canFloat = useCanFloatCamera();
  const float = canFloat ? onFloat : undefined;
  const screen = useFullScreen(feed, { fallback: !canFloat });
  return (
    <div className="feed-controls">
      <button type="button" aria-label="Zoom out" disabled={!zoom.canZoomOut} onClick={zoom.zoomOut}>
        <FeedIcon icon="zoomOut" />
      </button>
      <span className="zoom-level">{Math.round(zoom.scale * 100)}%</span>
      <button type="button" aria-label="Zoom in" disabled={!zoom.canZoomIn} onClick={zoom.zoomIn}>
        <FeedIcon icon="zoomIn" />
      </button>
      {light || float || screen.canFill ? <i aria-hidden="true" /> : null}
      {light ? (
        <LightAction name="Light" on={light.on} disabled={light.disabled} onToggle={light.onToggle} camera />
      ) : null}
      {float ? (
        <button type="button" aria-label="Float the camera" onClick={float}>
          <FeedIcon icon="float" />
        </button>
      ) : null}
      {screen.canFill ? (
        <button type="button" aria-label="Full screen" aria-pressed={screen.full} onClick={screen.toggle}>
          <FeedIcon icon="fullScreen" />
        </button>
      ) : null}
    </div>
  );
}
