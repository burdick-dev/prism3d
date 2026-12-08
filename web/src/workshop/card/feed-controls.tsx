import { type RefObject, useEffect, useState } from "react";
import { availableControls, type Control, type Printer } from "../data/printers";

/** The chamber light as the feed shows it; `null` when Prism3D can't switch it. */
export type FeedLight = { on: boolean; onToggle: () => void } | null;

export function feedLight(printer: Printer, onControl?: (control: Control) => void): FeedLight {
  if (!onControl || !availableControls(printer).light) return null;
  const on = printer.light_on === true;
  return { on, onToggle: () => onControl(on ? "light_off" : "light_on") };
}

const icon = {
  zoomOut: "M5 7h4M10.5 10.5 14 14",
  zoomIn: "M5 7h4M7 5v4M10.5 10.5 14 14",
  light: "M5.5 10.5a4 4 0 1 1 5 0V12h-5zM6 14h4",
  float:
    "M3.5 3h9A1.5 1.5 0 0 1 14 4.5v7a1.5 1.5 0 0 1-1.5 1.5h-9A1.5 1.5 0 0 1 2 11.5v-7A1.5 1.5 0 0 1 3.5 3zM8.5 8h3.5v3.5H8.5z",
  fullScreen: "M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10",
};

function Icon({ path, lens }: { path: string; lens?: boolean }) {
  return (
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
      {lens ? <circle cx="7" cy="7" r="4.5" /> : null}
      <path d={path} />
    </svg>
  );
}

/** Whether `target` fills the screen, kept up to date as the browser enters and leaves full screen. */
function useFullScreen(target: RefObject<HTMLElement | null>) {
  const [full, setFull] = useState(false);
  useEffect(() => {
    const changed = () => setFull(document.fullscreenElement === target.current && target.current !== null);
    document.addEventListener("fullscreenchange", changed);
    return () => document.removeEventListener("fullscreenchange", changed);
  }, [target]);
  // An iPhone can't put a page element in full screen.
  const canFill = typeof HTMLElement.prototype.requestFullscreen === "function";
  function toggle() {
    if (full) void document.exitFullscreen?.();
    else void target.current?.requestFullscreen?.();
  }
  return { full, canFill, toggle };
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
  onFloat?: () => void;
  feed: RefObject<HTMLElement | null>;
}) {
  const screen = useFullScreen(feed);
  return (
    <div className="feed-controls">
      <button type="button" aria-label="Zoom out" disabled={!zoom.canZoomOut} onClick={zoom.zoomOut}>
        <Icon path={icon.zoomOut} lens />
      </button>
      <span className="zoom-level">{Math.round(zoom.scale * 100)}%</span>
      <button type="button" aria-label="Zoom in" disabled={!zoom.canZoomIn} onClick={zoom.zoomIn}>
        <Icon path={icon.zoomIn} lens />
      </button>
      {light || onFloat || screen.canFill ? <i aria-hidden="true" /> : null}
      {light ? (
        <button type="button" aria-label="Light" aria-pressed={light.on} onClick={light.onToggle}>
          <Icon path={icon.light} />
        </button>
      ) : null}
      {onFloat ? (
        <button type="button" aria-label="Float the camera" onClick={onFloat}>
          <Icon path={icon.float} />
        </button>
      ) : null}
      {screen.canFill ? (
        <button type="button" aria-label="Full screen" aria-pressed={screen.full} onClick={screen.toggle}>
          <Icon path={icon.fullScreen} />
        </button>
      ) : null}
    </div>
  );
}
