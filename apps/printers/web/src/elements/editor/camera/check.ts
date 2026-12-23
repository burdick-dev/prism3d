import { html, nothing } from "lit";
import type { Printer } from "../../../fleet-data/printers";
import { printersOwner } from "../../../fleet-data/resources";
import type { EditorHost } from "../local";
import { notices } from "../local-api";
import { post, probe, responseBody, signInAgain } from "../requests";
import { button } from "../view";

export type Format = NonNullable<Printer["camera_config"]>["kind"];
type Target =
  | { source: "url"; camera_kind: Format }
  | { source: "saved"; printer_id: Printer["id"]; camera_kind?: Format }
  | { source: "snapshot" | "builtin"; printer_id: Printer["id"] }
  | { source: "usb"; usb_id: string }
  | { source: "discovered"; printer_id: Printer["id"]; uid?: string };
type Check = Exclude<Target, { source: "url" }> | { source: "url"; camera_kind: Format; camera: string };
type Result = { code: string; message: string };

const formats = new Map([
  ["rtsp", "RTSP"],
  ["mjpeg", "MJPEG"],
  ["snapshot", "Snapshot"],
  ["usb", "USB"],
  ["webrtc", "WebRTC"],
]);
const retry = { code: "retry", message: "Could not complete the camera test. Check your connection and try again." };

function positive(value: unknown): value is number {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0;
}

function frame(body: Record<string, unknown>, port: string): Result {
  const { width, height, bytes, elapsed_ms, kind } = body;
  const format = typeof kind === "string" ? formats.get(kind) : undefined;
  if (
    !format ||
    !positive(width) ||
    !positive(height) ||
    !positive(bytes) ||
    !(elapsed_ms === 0 || positive(elapsed_ms))
  )
    return retry;
  const size = bytes >= 1024 ? `${Math.round(bytes / 1024)} KiB` : `${bytes} bytes`;
  const message = `${format} frame received · ${width} × ${height} · ${size} JPEG · ${elapsed_ms} ms`;
  return { code: "received", message: port ? `${message} · ${port}` : message };
}

function failure(error: unknown, port: string, source: Check["source"]) {
  const prefix = port ? `${port}: ` : "";
  switch (error) {
    case "liveview":
      return `${port || "Camera port"} is closed. Check LAN Mode Liveview in the printer’s network settings.`;
    case "no_frame":
      return port
        ? `${port} is open, but no usable frame arrived. Check the printer’s LAN access code and camera settings.`
        : "No usable frame arrived. Check the camera feed and format, then try again.";
    case "certificate":
      return `${prefix}The camera certificate could not be verified. Check the printer's address and serial in Edit printer.`;
    case "page":
      return `${prefix}That address returned a web page. Use the direct stream or JPEG URL instead.`;
    case "unsupported":
      return `${prefix}Unsupported camera format. Try another feed or a JPEG snapshot URL.`;
    case "unreachable":
      return source === "usb"
        ? notices.usbCamera
        : `${prefix}Camera unreachable. Check the address and network connection from the Prism3D host.`;
    default:
      return undefined;
  }
}

const refusals: Record<number, Result> = {
  401: { code: "signed_out", message: notices.signedOut },
  403: { code: "forbidden", message: "Sign in as a workshop administrator to test cameras." },
  404: { code: "not_found", message: "Printer or camera not found. Check the selected source and try again." },
  422: { code: "bad_camera", message: notices.badCamera },
};

function result(status: number, body: Record<string, unknown>, source: Check["source"]): Result {
  const port = positive(body["port"]) ? `Port ${body["port"]}` : "";
  if (status === 200) return frame(body, port);
  const code = body["error"];
  if (status === 502 && typeof code === "string") {
    const message = failure(code, port, source);
    if (message) return { code, message };
  }
  return refusals[status] ?? retry;
}

function draft(target: Target, snapshot: boolean, form: HTMLFormElement | null): Check {
  if (target.source !== "url") return target;
  // Read only the requested address on click. Never hold it in render state or a cache key.
  const field = form?.elements.namedItem(snapshot ? "snapshot_url" : "camera");
  return { ...target, camera: field instanceof HTMLInputElement ? field.value.trim() : "" };
}

export class CameraTest {
  private state: { kind: "testing"; request: AbortController } | { kind: "done"; result: Result } | undefined;
  private key: string | undefined;

  constructor(private readonly host: EditorHost) {}

  reset() {
    if (this.state?.kind === "testing") this.state.request.abort();
    this.state = this.key = undefined;
  }

  private async test(target: Check) {
    if (this.state?.kind === "testing") return;
    const request = new AbortController();
    this.state = { kind: "testing", request };
    const { runtime, document, update } = this.host;
    update();
    let ended: Result;
    try {
      ended = await probe(runtime, printersOwner, request.signal, async (context) => {
        const response = await post(context, "camera/test", target);
        return result(response.status, await responseBody(response), target.source);
      });
    } catch {
      ended = retry;
    }
    if (request.signal.aborted) return;
    if (ended.code === "signed_out") signInAgain(runtime, document);
    this.state = { kind: "done", result: ended };
    update();
  }

  render(target?: Target, revision = "", snapshot = false) {
    const key = target && JSON.stringify([target, revision]);
    if (key !== this.key) this.reset();
    this.key = key;
    if (!target) return nothing;
    const result = this.state?.kind === "done" ? this.state.result : undefined;
    const testing = this.state?.kind === "testing";
    return html`<div>
      ${button(
        snapshot ? "Test snapshot" : "Test camera",
        (event) => {
          const form = event.currentTarget instanceof HTMLButtonElement ? event.currentTarget.form : null;
          void this.test(draft(target, snapshot, form));
        },
        testing,
        "link",
      )}
      ${
        target.source === "builtin"
          ? html`<p class="printers-editor-hint">Tests the built-in camera using the saved printer connection, not unsaved printer details.</p>`
          : nothing
      }
      <div class="printers-editor-hint" role="status" data-outcome=${result?.code ?? nothing}>
        ${testing ? (snapshot ? "Testing snapshot…" : "Testing camera…") : result?.message}
      </div>
    </div>`;
  }
}
