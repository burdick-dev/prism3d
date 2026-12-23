export const fieldLabels = {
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
} as const;

export type OverlayField = keyof typeof fieldLabels;
export const fields = Object.keys(fieldLabels) as OverlayField[];
export const styles = { classic: "Classic", ribbon: "Ribbon", minimal: "Minimal" } as const;

export type OverlayOptions = {
  layout: "landscape" | "portrait";
  style: keyof typeof styles;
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

export function overlayUrl(base: URL, options: OverlayOptions, token: string) {
  const url = new URL("/overlay", base.origin);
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
  // This is the external OBS address, never a Supervisor session-specific ingress path.
  url.hash = token;
  return url.href;
}

export function frameRate(fps: number) {
  return fps === 0 ? "Original" : `${fps} fps`;
}

export function outputSize({ layout, fps }: OverlayOptions) {
  return `${layout === "portrait" ? "1080 × 1920" : "1920 × 1080"} · ${frameRate(fps)}`;
}
