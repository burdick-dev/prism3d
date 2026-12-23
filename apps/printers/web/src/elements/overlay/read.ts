import type { CameraOrientation } from "../../overlay/camera-browser";
import type { OverlayData } from "../../overlay/graphics";

const cameraKinds = ["rtsp", "webrtc", "mjpeg", "usb", "snapshot"] as const;

export type SharedCamera = {
  readonly kind: (typeof cameraKinds)[number];
  readonly mjpeg_fallback?: boolean;
  readonly orientation?: CameraOrientation;
};

export type Shared = { readonly data: OverlayData; readonly camera?: SharedCamera };
type Read = { readonly status: "ready"; readonly shared: Shared } | { readonly status: "unavailable" | "denied" };

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function hasNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function publicData(value: unknown): OverlayData | undefined {
  if (!object(value)) return;
  const data: OverlayData = {};
  for (const key of ["name", "model", "status", "file"] as const) {
    const text = value[key];
    if (text == null) continue;
    if (typeof text !== "string") return;
    data[key] = text;
  }
  for (const key of ["progress", "layer", "total_layers", "left", "nozzle", "bed", "chamber"] as const) {
    const number = value[key];
    if (number == null) continue;
    if (!hasNumber(number)) return;
    data[key] = number;
  }
  return data;
}

function publicOrientation(value: unknown): CameraOrientation | undefined {
  if (!object(value)) return;
  const { rotation, flip_horizontal, flip_vertical } = value;
  if (hasNumber(rotation) && typeof flip_horizontal === "boolean" && typeof flip_vertical === "boolean") {
    return { rotation, flip_horizontal, flip_vertical };
  }
  return undefined;
}

function publicCamera(value: unknown): SharedCamera | undefined {
  if (!object(value)) return;
  const { kind: reportedKind, mjpeg_fallback = false, orientation } = value;
  const kind = cameraKinds.find((candidate) => candidate === reportedKind);
  if (!kind || typeof mjpeg_fallback !== "boolean") return;
  const transform = publicOrientation(orientation);
  if (orientation != null && !transform) return;
  return { kind, mjpeg_fallback, ...(transform && { orientation: transform }) };
}

function publicAnswer(value: unknown): Shared | undefined {
  if (!object(value)) return;
  const data = publicData(value["data"]);
  if (!data) return;
  const camera = publicCamera(value["camera"]);
  if (value["camera"] != null && !camera) return;
  return camera ? { data, camera } : { data };
}

/** A link is a read-only grant, not a workshop session or an owner-scoped runtime resource. */
export async function readOverlay(token: string, request: AbortController): Promise<Read> {
  const deadline = setTimeout(() => request.abort(), 5000);
  try {
    const response = await fetch("/api/overlay", {
      credentials: "omit",
      redirect: "error",
      cache: "no-store",
      signal: request.signal,
      headers: { Authorization: `Bearer ${token}` },
    });
    if (response.status === 401) return { status: "denied" };
    const shared = response.ok ? publicAnswer(await response.json()) : undefined;
    return shared ? { status: "ready", shared } : { status: "unavailable" };
  } catch {
    // A timeout, transport or parse failure blanks the output before retrying.
    return { status: "unavailable" };
  } finally {
    clearTimeout(deadline);
  }
}

export function followOverlay(token: string, publish: (value: Shared | null) => void) {
  let request: AbortController | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  async function poll() {
    request = new AbortController();
    const read = await readOverlay(token, request);
    if (stopped) return;
    publish(read.status === "ready" ? read.shared : null);
    if (read.status !== "denied") timer = setTimeout(poll, 2000);
  }
  void poll();
  return () => {
    stopped = true;
    clearTimeout(timer);
    request?.abort();
  };
}
