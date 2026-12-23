import { html, nothing, svg } from "lit";
import type { FleetPrinter } from "../fleet-data/fleet-printer";
import type { CameraAction, FeedLight } from "./types";

const paths = {
  zoomOut: "M5 7h4M10.5 10.5 14 14",
  zoomIn: "M5 7h4M7 5v4M10.5 10.5 14 14",
  float: "M2 3h12v10H2zM8 8h4v3H8z",
  full: "M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10",
  card: "M2.5 2.5h4v4h-4zM9.5 2.5h4v4h-4zM2.5 9.5h4v4h-4zM9.5 9.5h4v4h-4z",
  collapse: "m3 10 5-5 5 5",
  reopen: "m3 6 5 5 5-5",
  close: "M4 4l8 8m0-8-8 8",
};

export function feedIcon(icon: keyof typeof paths) {
  return html`<svg class="printers-camera-glyph" width="16" height="16" viewBox="0 0 16 16" aria-hidden="true" focusable="false">
    ${icon === "zoomIn" || icon === "zoomOut" ? svg`<circle cx="7" cy="7" r="4.5" />` : nothing}
    <path d=${paths[icon]} />
  </svg>`;
}

export function cameraButton(name: string, pressed: boolean, onToggle: () => void, className = "camera-button") {
  return html`<button type="button" class=${`icon-button ${className}`}
    aria-label=${`Camera on ${name}`} aria-pressed=${pressed ? "true" : "false"} @click=${onToggle}>
    <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
      <path d="M2.5 5h2.2l1.2-1.6h4.2L11.3 5h2.2v7.5h-11z"
        fill="none" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round" />
      <circle cx="8" cy="8.6" r="2.1" fill="none" stroke="currentColor" stroke-width="1.3" />
    </svg>
  </button>`;
}

interface TileAction {
  readonly icon: "float" | "full" | "card" | "collapse" | "reopen";
  readonly label: string;
  readonly onClick: (event: MouseEvent) => void;
  readonly focusTarget?: CameraAction | "return" | undefined;
  readonly pressed?: boolean;
  readonly disabled?: boolean;
  readonly className?: string;
}

export function cameraTileAction({
  icon,
  label,
  onClick,
  focusTarget,
  pressed,
  disabled,
  className = "printers-camera-tile-action",
}: TileAction) {
  return html`<button type="button" class=${className} data-camera-focus=${focusTarget ?? nothing}
    aria-label=${label} aria-pressed=${pressed === undefined ? nothing : pressed ? "true" : "false"}
    title=${label} ?disabled=${disabled} @click=${onClick}>
    <span class="printers-camera-tile-icon">${feedIcon(icon)}</span>
  </button>`;
}

/** Properties for the runtime placement of a collapsed or camera-less row. */
export function cameraRow(printer: FleetPrinter, hasSnapshot = false) {
  return { presentation: "row", printerId: printer.id, printer, hasSnapshot };
}

export function cameraLight(light: FeedLight, overlay = false) {
  if (!light) return nothing;
  const hint = light.on ? "Turn light off" : "Turn light on";
  return html`<span class="printers-camera-light-action">
    <button type="button" class="printers-camera-light" ?data-overlay=${overlay} aria-label="Light" aria-pressed=${light.on ? "true" : "false"}
      ?disabled=${light.disabled} title=${hint} @click=${light.onToggle}>
      <svg aria-hidden="true" width="22" height="22" viewBox="0 0 16 16" fill="none"
        stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round">
        <path d="M5.5 10.5a4 4 0 1 1 5 0V12h-5z" fill=${light.on ? "var(--light-on)" : "none"} />
        <path d="M6 14h4" />
        ${light.on ? svg`<path d="M8 .65v.7M1.7 2.9l.85.65m10.9 0 .85-.65M.75 7h.85m12.8 0h.85" />` : nothing}
      </svg>
    </button>
    <span class="printers-camera-light-hint" aria-hidden="true">${hint}</span>
  </span>`;
}
