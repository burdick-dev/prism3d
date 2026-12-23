import { defaultOverlay, fieldLabels, type OverlayField, type OverlayOptions } from "../../settings/overlay-options";
import { cameraFrameRates } from "../../settings/preferences";

function color(value: string | null, fallback: string) {
  return value && /^#[\da-f]{6}$/i.test(value) ? value : fallback;
}

function opacity(value: string | null) {
  if (!value || !/^-?\d+(\.\d+)?$/.test(value)) return defaultOverlay.opacity;
  return Math.max(0, Math.min(100, Number(value)));
}

function selectedFields(value: string | null) {
  // An explicit empty or unrecognized selection must not turn default details back on.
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
