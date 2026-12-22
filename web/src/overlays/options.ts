import { cameraFrameRates } from "../workshop/data/camera-preferences";

export type OverlayField =
  | "name"
  | "model"
  | "status"
  | "file"
  | "progress"
  | "layers"
  | "left"
  | "nozzle"
  | "bed"
  | "chamber";

export const fieldLabels: Record<OverlayField, string> = {
  name: "Printer name",
  model: "Model",
  status: "Status",
  file: "File name",
  progress: "Progress bar",
  layers: "Layers",
  left: "Time left",
  nozzle: "Nozzle",
  bed: "Bed",
  chamber: "Chamber",
};

export type OverlayOptions = {
  layout: "landscape" | "portrait";
  style: "classic" | "ribbon" | "minimal";
  size: "small" | "medium" | "large";
  fps: number;
  opacity: number;
  from: string;
  to: string;
  logo: boolean;
  video: boolean;
  fields: OverlayField[];
};

export const defaultOverlay: OverlayOptions = {
  layout: "landscape",
  style: "classic",
  size: "medium",
  fps: 5,
  opacity: 85,
  from: "#63e6ce",
  to: "#5598ff",
  logo: true,
  video: true,
  fields: ["name", "status", "progress", "layers", "left", "nozzle", "bed"],
};

export function overlayUrl(options: OverlayOptions, token: string): string {
  const url = new URL("/overlay", window.location.origin);
  url.search = new URLSearchParams({
    layout: options.layout,
    style: options.style,
    size: options.size,
    fps: String(options.fps),
    opacity: String(options.opacity),
    from: options.from,
    to: options.to,
    logo: options.logo ? "1" : "0",
    video: options.video ? "1" : "0",
    fields: options.fields.join(","),
  }).toString();
  url.hash = token;
  return url.href;
}

function color(value: string | null, fallback: string) {
  return value && /^#[\da-f]{6}$/i.test(value) ? value : fallback;
}

function opacity(value: string | null) {
  if (!value || !/^-?\d+(\.\d+)?$/.test(value)) return defaultOverlay.opacity;
  return Math.max(0, Math.min(100, Number(value)));
}

function selectedFields(value: string | null) {
  // An explicit empty (or entirely unrecognized) selection must not start sharing defaults.
  if (value === null) return [...defaultOverlay.fields];
  return [...new Set(value.split(","))].filter((field): field is OverlayField => Object.hasOwn(fieldLabels, field));
}

export function parseOverlay(search: string): OverlayOptions {
  const params = new URLSearchParams(search);
  const layout = params.get("layout");
  const style = params.get("style");
  const size = params.get("size");
  const fps = params.get("fps");
  return {
    layout: layout === "portrait" ? layout : defaultOverlay.layout,
    style: style === "ribbon" || style === "minimal" ? style : defaultOverlay.style,
    size: size === "small" || size === "large" ? size : defaultOverlay.size,
    fps: cameraFrameRates.find((rate) => String(rate) === fps) ?? defaultOverlay.fps,
    opacity: opacity(params.get("opacity")),
    from: color(params.get("from"), defaultOverlay.from),
    to: color(params.get("to"), defaultOverlay.to),
    logo: params.has("logo") ? params.get("logo") === "1" : defaultOverlay.logo,
    video: params.has("video") ? params.get("video") === "1" : defaultOverlay.video,
    fields: selectedFields(params.get("fields")),
  };
}
