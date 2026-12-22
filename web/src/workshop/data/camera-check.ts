import { loginPath } from "../../sign-in/flow";
import type { CameraConfig } from "./camera";
import { cameraCertificateMessage } from "./camera-stream";
import { notices } from "./requests";

export type CameraCheck =
  | { source: "url"; camera: string; camera_kind: CameraConfig["kind"] }
  | { source: "saved"; printer_id: string; camera_kind?: CameraConfig["kind"] | undefined }
  | { source: "snapshot" | "builtin"; printer_id: string }
  | { source: "usb"; usb_id: string }
  | { source: "discovered"; printer_id: string; uid?: string | undefined };

const formats = { rtsp: "RTSP", mjpeg: "MJPEG", snapshot: "Snapshot", usb: "USB", webrtc: "WebRTC" };
/** How a test ended: `code` names the outcome for a test, and `message` is what a person reads. */
export type CameraResult = { code: string; message: string };
const retry: CameraResult = {
  code: "retry",
  message: "Could not complete the camera test. Check your connection and try again.",
};

type Measurement = {
  kind: keyof typeof formats;
  width: number;
  height: number;
  bytes: number;
  elapsed_ms: number;
};

type Reply = Partial<Measurement> & {
  port?: number;
  error?: string;
};

function positive(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0;
}

function measured(body: Reply): body is Measurement {
  const { width, height, bytes, elapsed_ms } = body;
  return (
    positive(width) &&
    positive(height) &&
    positive(bytes) &&
    (elapsed_ms === 0 || positive(elapsed_ms)) &&
    typeof body.kind === "string" &&
    Object.hasOwn(formats, body.kind)
  );
}

function received(body: Reply, port: string): CameraResult {
  if (!measured(body)) return retry;
  const { kind, width, height, bytes, elapsed_ms } = body;
  const size = bytes >= 1024 ? `${Math.round(bytes / 1024)} KiB` : `${bytes} bytes`;
  const frame = `${formats[kind]} frame received · ${width} × ${height} · ${size} JPEG · ${elapsed_ms} ms`;
  return { code: "received", message: port ? `${frame} · ${port}` : frame };
}

function failure(error: string | undefined, port: string, source: CameraCheck["source"]): CameraResult {
  const message = failureMessage(error, port, source);
  return message && error ? { code: error, message } : retry;
}

function failureMessage(error: string | undefined, port: string, source: CameraCheck["source"]) {
  const prefix = port ? `${port}: ` : "";
  switch (error) {
    case "liveview":
      return `${port || "Camera port"} is closed. Check LAN Mode Liveview in the printer’s network settings.`;
    case "no_frame":
      return port
        ? `${port} is open, but no usable frame arrived. Check the printer’s LAN access code and camera settings.`
        : "No usable frame arrived. Check the camera feed and format, then try again.";
    case "certificate":
      return prefix + cameraCertificateMessage;
    case "page":
      return `${prefix}That address returned a web page. Use the direct stream or JPEG URL instead.`;
    case "unsupported":
      return `${prefix}Unsupported camera format. Try another feed or a JPEG snapshot URL.`;
    case "unreachable":
      if (source === "usb") return notices.usbCamera;
      return `${prefix}Camera unreachable. Check the address and network connection from the Prism3D host.`;
    default:
      return null;
  }
}

const refusals: Record<number, CameraResult> = {
  401: { code: "signed_out", message: notices.signedOut },
  403: { code: "forbidden", message: "Sign in as a workshop administrator to test cameras." },
  404: { code: "not_found", message: "Printer or camera not found. Check the selected source and try again." },
  422: { code: "bad_camera", message: notices.badCamera },
};

/** Only recognized codes and frame measurements may appear in the form. */
function result(status: number, body: Reply, source: CameraCheck["source"]): CameraResult {
  const port = positive(body.port) ? `Port ${body.port}` : "";
  if (status === 200) return received(body, port);
  if (status === 502) return failure(body.error, port, source);
  return refusals[status] ?? retry;
}

/** A one-shot check, not a saved change or a cacheable read. */
export async function checkCamera(target: CameraCheck, signal: AbortSignal): Promise<CameraResult> {
  try {
    const response = await fetch("/api/printers/camera/test", {
      method: "POST",
      credentials: "same-origin",
      headers: { Accept: "application/json", "Content-Type": "application/json" },
      body: JSON.stringify(target),
      signal,
    });
    if (response.status === 401) window.location.assign(loginPath(window.location.pathname));
    const body = await response.json().catch(() => null);
    return result(response.status, body ?? {}, target.source);
  } catch {
    return retry;
  }
}
