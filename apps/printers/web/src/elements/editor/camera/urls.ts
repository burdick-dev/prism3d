import { html, nothing } from "lit";
import { keyed } from "lit/directives/keyed.js";
import { live } from "lit/directives/live.js";
import type { Printer } from "../../../fleet-data/printers";
import type { EditorHost } from "../local";
import { button, field, inputValue } from "../view";
import { CameraTest, type Format } from "./check";

function addressType(value: string) {
  if (!value.trim()) return null;
  return /^https?:\/\//i.test(value.trim()) ? "http" : "other";
}

export function snapshotWarning() {
  return html`<p class="printers-editor-hint">Changing the camera clears the saved snapshot URL.</p>`;
}

export class CameraUrls {
  private streamType: ReturnType<typeof addressType> = null;
  private overrideFormat: Format | undefined;
  private forgetStream = false;
  private forgetStill = false;
  private replacementStill = false;
  private readonly stream: CameraTest;
  private readonly still: CameraTest;

  constructor(
    private readonly host: EditorHost,
    private readonly edited: () => void,
  ) {
    this.stream = new CameraTest(host);
    this.still = new CameraTest(host);
  }

  reset() {
    this.stream.reset();
    this.still.reset();
    this.streamType = null;
    this.overrideFormat = undefined;
    this.forgetStream = this.forgetStill = this.replacementStill = false;
  }

  private editStream(value: string) {
    const next = addressType(value);
    if (next !== this.streamType) this.overrideFormat = undefined;
    if (Boolean(next) !== Boolean(this.streamType)) this.resetStill();
    this.streamType = next;
    this.stream.reset();
    this.edited();
  }

  private format(value: string) {
    if (value !== "auto" && value !== "mjpeg" && value !== "snapshot") return;
    if (value === "snapshot" || this.overrideFormat === "snapshot") this.resetStill();
    this.overrideFormat = value;
    this.stream.reset();
    this.edited();
  }

  private forget(value: boolean) {
    this.forgetStream = value;
    this.stream.reset();
    this.resetStill();
    this.overrideFormat = undefined;
    this.edited();
  }

  private resetStill() {
    this.still.reset();
    this.forgetStill = this.replacementStill = false;
  }

  streamFields(printer: Printer | undefined, builtIn: boolean, required: boolean, changed: boolean) {
    if (this.forgetStream) return this.forgottenStream(builtIn ? printer : undefined);
    const replacing = this.streamType !== null;
    const { saved, initial, kind, showFormat, revision } = this.streamConfig(printer, builtIn);
    const jpeg = snapshotsOnly(kind, initial, replacing, printer, saved?.kind);
    return html`
      ${field(this.host.id, {
        label: required ? "Camera URL" : "Camera URL (optional)",
        name: "camera",
        inputmode: "url",
        autocomplete: "off",
        required,
        placeholder: saved?.shown ?? "rtsp://camera.local/live",
        hint: cameraHint(Boolean(saved), builtIn),
        input: ({ value }) => this.editStream(value),
      })}
      ${saved && !replacing ? button("Forget the saved camera", () => this.forget(true), false, "danger-link") : nothing}
      ${showFormat ? this.formatField(kind, initial) : nothing}
      ${this.stream.render(streamTarget(printer, kind, initial, replacing, Boolean(saved), builtIn), revision)}
      ${this.snapshot(printer, changed || replacing, jpeg)}
    `;
  }

  private streamConfig(printer: Printer | undefined, builtIn: boolean) {
    const saved = (printer?.camera_config?.custom ?? !builtIn) ? printer?.camera : null;
    const initial = this.streamType === null ? (printer?.camera_config?.kind ?? "auto") : "auto";
    const kind = this.overrideFormat ?? initial;
    const showFormat = (this.streamType ?? addressType(saved?.shown ?? "")) === "http";
    const revision = `${saved?.revision ?? ""}:${printer?.connection_revision ?? ""}`;
    return { saved, initial, kind, showFormat, revision };
  }

  private formatField(kind: Format, initial: Format) {
    return html`<label class="printers-editor-field">Camera format
      <select class="printers-editor-input" name=${kind === initial ? nothing : "camera_kind"} .value=${live(kind)}
        @change=${(event: Event) => this.format(inputValue(event))}>
        <option value="auto">Auto (from URL)</option><option value="snapshot">JPEG snapshots</option>
        <option value="mjpeg">MJPEG stream</option>
      </select>
    </label>`;
  }

  private forgottenStream(printer: Printer | undefined) {
    return html`<p class="printers-editor-hint">
      <input type="hidden" name="forget_camera" value="1"><input type="hidden" name="camera" value="">
      The saved camera and its snapshot URL will be forgotten when you save. ${this.keep(() => this.forget(false))}
    </p>${this.stream.render(printer ? { source: "builtin", printer_id: printer.id } : undefined, printer?.connection_revision)}`;
  }

  snapshot(printer?: Printer, changed = false, jpeg = false) {
    const saved = printer?.camera_config?.snapshot;
    return html`${saved && (jpeg || changed) ? snapshotWarning() : nothing}
      ${jpeg ? nothing : keyed(changed, this.snapshotFields(changed ? undefined : printer))}`;
  }

  private snapshotFields(printer?: Printer) {
    const saved = printer?.camera_config?.snapshot;
    const keep = () => this.setForgetStill(false);
    if (saved && this.forgetStill)
      return html`<p class="printers-editor-hint"><input type="hidden" name="forget_snapshot_url" value="1">
        The snapshot URL will be forgotten when you save. ${this.keep(keep)}
      </p>`;
    const target = this.replacementStill
      ? ({ source: "url", camera_kind: "snapshot" } as const)
      : printer && saved
        ? ({ source: "snapshot", printer_id: printer.id } as const)
        : undefined;
    return html`${field(this.host.id, {
      label: "Snapshot URL (optional)",
      name: "snapshot_url",
      inputmode: "url",
      autocomplete: "off",
      placeholder: saved ?? "https://camera.local/snapshot.jpg",
      hint: saved
        ? "Leave empty to keep the saved snapshot URL."
        : "HTTP or HTTPS JPEG for stills and finish photos. Without a stream, this becomes the camera feed.",
      input: ({ value }) => {
        this.replacementStill = Boolean(value.trim());
        this.still.reset();
        this.edited();
      },
    })}
      ${saved && !this.replacementStill ? button("Forget the saved snapshot URL", () => this.setForgetStill(true), false, "danger-link") : nothing}
      ${this.still.render(target, printer?.camera?.still_revision, true)}
    `;
  }

  private setForgetStill(forget: boolean) {
    this.still.reset();
    this.forgetStill = forget;
    this.edited();
  }

  private keep(keep: () => void) {
    return button("Keep it", keep, false, "link");
  }
}

function cameraHint(saved: boolean, builtIn: boolean) {
  if (saved) return "A camera is saved. Leave this empty to keep it, or enter a new address.";
  const formats = "RTSP, MJPEG or a JPEG snapshot URL.";
  return builtIn ? `${formats} Leave empty to use the built-in camera.` : formats;
}

function snapshotsOnly(
  kind: Format,
  initial: Format,
  replacing: boolean,
  printer: Printer | undefined,
  savedKind?: string,
) {
  if (replacing || kind !== "auto") return kind === "snapshot";
  return initial === "auto" ? savedKind === "snapshot" : printer?.camera_config?.auto_snapshot === true;
}

function streamTarget(
  printer: Printer | undefined,
  kind: Format,
  initial: Format,
  replacing: boolean,
  saved: boolean,
  builtIn: boolean,
) {
  if (replacing) return { source: "url", camera_kind: kind } as const;
  if (!printer) return undefined;
  if (saved)
    return { source: "saved", printer_id: printer.id, ...(kind !== initial && { camera_kind: kind }) } as const;
  if (builtIn) return { source: "builtin", printer_id: printer.id } as const;
  return undefined;
}
