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
const retry = "Could not complete the camera test. Check your connection and try again.";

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

function received(body: Reply, port: string) {
  if (!measured(body)) return retry;
  const { kind, width, height, bytes, elapsed_ms } = body;
  const size = bytes >= 1024 ? `${Math.round(bytes / 1024)} KiB` : `${bytes} bytes`;
  const frame = `${formats[kind]} frame received · ${width} × ${height} · ${size} JPEG · ${elapsed_ms} ms`;
  return port ? `${frame} · ${port}` : frame;
}

function failure(error: string | undefined, port: string, source: CameraCheck["source"]) {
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
      return retry;
  }
}

/** Only recognized codes and frame measurements may appear in the form. */
function result(status: number, body: Reply, source: CameraCheck["source"]) {
  const port = positive(body.port) ? `Port ${body.port}` : "";
  if (status === 200) return received(body, port);
  if (status === 401) return notices.signedOut;
  if (status === 403) return "Sign in as a workshop administrator to test cameras.";
  if (status === 404) return "Printer or camera not found. Check the selected source and try again.";
  if (status === 422) return notices.badCamera;
  if (status === 502) return failure(body.error, port, source);
  return retry;
}

/** A one-shot check, not a saved change or a cacheable read. */
export async function checkCamera(target: CameraCheck, signal: AbortSignal): Promise<string> {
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
