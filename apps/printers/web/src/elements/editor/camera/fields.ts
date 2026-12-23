import { html, nothing } from "lit";
import { keyed } from "lit/directives/keyed.js";
import type { Printer } from "../../../fleet-data/printers";
import type { EditorHost } from "../local";
import { CameraTest } from "./check";
import { UsbDevices } from "./devices";
import { automaticHint, cameraList, discoveredTest, savedChoices, specificHint } from "./discovery";
import { type Rotation, rotationField, SavedPreview } from "./preview";
import { CameraUrls, snapshotWarning } from "./urls";

export class CameraFields {
  private readonly initial: string;
  private readonly initialAngle: Rotation | undefined;
  private readonly urls: CameraUrls;
  private readonly deviceTest: CameraTest;
  private readonly discovery: CameraTest;
  private readonly devices: UsbDevices;
  private readonly preview: SavedPreview;
  private source: string;
  private angle: Rotation | undefined;
  private edited = false;

  constructor(
    private readonly host: EditorHost,
    private readonly protocol: string,
    printer?: Printer,
  ) {
    const { runtime, update } = host;
    const usb = printer?.camera_config?.usb_id;
    this.initial = protocol === "moonraker" ? savedChoices(printer).saved : usb ? `usb:${usb}` : "local";
    this.source = this.initial;
    this.initialAngle = this.angle = printer?.camera_rotation;
    this.deviceTest = new CameraTest(host);
    this.discovery = new CameraTest(host);
    this.devices = new UsbDevices(runtime, update);
    this.preview = new SavedPreview(runtime, update);
    this.urls = new CameraUrls(host, () => {
      this.edited = true;
      this.preview.reset();
      update();
    });
    this.devices.use(this.initial.startsWith("usb:"));
  }

  dispose() {
    this.urls.reset();
    this.deviceTest.reset();
    this.discovery.reset();
    this.devices.use(false);
    this.preview.reset();
  }

  private choose = (source: string) => {
    if (this.source === source) return;
    this.deviceTest.reset();
    this.discovery.reset();
    this.preview.reset();
    this.urls.reset();
    this.source = source;
    this.devices.use(source.startsWith("usb:"));
    this.host.update();
  };

  private option(value: string, label: string, hint?: string, alternate?: string, disabled = false) {
    const checked =
      alternate !== undefined ? this.source.startsWith(value === "usb" ? "usb:" : "uid:") : this.source === value;
    return html`<div>
      <label class="printers-editor-choice"><input class="printers-editor-check" type="radio" name="camera_source" value=${value}
        .checked=${checked} ?disabled=${disabled} @change=${() => this.choose(alternate ?? value)}>${label}
      </label>
      ${hint ? html`<p class="printers-editor-hint printers-editor-camera-indent">${hint}</p>` : nothing}
    </div>`;
  }

  private usb() {
    const { source, initial } = this;
    const saved = initial.startsWith("usb:") ? initial.slice(4) : "";
    return html`${this.option("usb", "USB camera", "Connect a camera to the Prism3D host, not the device running this browser.", `usb:${saved}`)}
      ${source.startsWith("usb:") ? this.devices.render(source.slice(4), saved, this.choose, this.deviceTest) : nothing}`;
  }

  private rotation() {
    return rotationField(this.initialAngle, this.angle, (angle) => {
      this.angle = angle;
      this.host.update();
    });
  }

  private local(printer?: Printer) {
    const builtIn = this.protocol === "bambu";
    const { source, initial } = this;
    const local = source === "local";
    return html`${this.option(
      "local",
      builtIn ? "Built-in camera or URL" : "Camera URL",
      local && source !== initial ? "Saving will remove the USB camera from this printer." : undefined,
    )}
      ${
        local
          ? html`<div class="printers-editor-camera-custom">
        ${this.urls.streamFields(printer, builtIn, false, source !== initial)}
        ${
          builtIn
            ? nothing
            : html`<p class="printers-editor-hint">For Buddy3D, use <code>rtsp://192.168.1.72/live</code> with the camera’s own IP,
          not the printer’s. Local RTSP is unencrypted. This feed is shared with the workshop.</p>`
        }
      </div>`
          : nothing
      }
      ${this.usb()}
      ${!local ? keyed(source, this.urls.snapshot(printer, source !== initial)) : nothing}
      ${this.rotation()}${sharing()}
    `;
  }

  private moonraker(printer?: Printer) {
    const { saved, automatic, cameras } = savedChoices(printer);
    const { source, initial } = this;
    const uid = source.startsWith("uid:") ? source.slice(4) : undefined;
    return html`
      ${this.option("automatic", "Automatic", automaticHint(Boolean(printer), source === "automatic", automatic))}
      ${
        printer
          ? html`
        ${this.option("specific", "A specific camera", specificHint(cameras, uid), `uid:${automatic?.uid ?? ""}`, !automatic && !uid)}
        ${cameraList(cameras, uid, source === "automatic" ? automatic?.uid : undefined, this.choose)}
        ${discoveredTest(this.discovery, printer, source)}
      `
          : nothing
      }
      ${this.option("custom", "Custom URL", "Use a camera address instead of the cameras the printer lists.")}
      ${
        source === "custom"
          ? html`<div class="printers-editor-camera-custom">
        ${this.urls.streamFields(printer, false, saved !== "custom" || !printer?.camera, source !== initial)}
      </div>`
          : nothing
      }
      ${this.usb()}
      ${this.option("disabled", "Disabled", "Prism3D won’t use a camera for this printer until you change this setting.")}
      ${keyed(source, this.selected(printer, saved))}
    `;
  }

  private selected(printer: Printer | undefined, saved: string) {
    const { source, initial } = this;
    if (source === "disabled")
      return source !== initial && printer?.camera_config?.snapshot ? snapshotWarning() : nothing;
    return html`
      ${source !== "custom" ? this.urls.snapshot(printer, source !== initial) : nothing}
      ${this.rotation()}${sharing()}
      ${printer?.camera && saved === source && !this.edited ? this.preview.render(printer.id, printer.camera, this.angle) : nothing}
    `;
  }

  render(printer?: Printer) {
    return html`<fieldset class="printers-editor-camera">
      <legend class="printers-editor-legend">Camera</legend>
      ${printer || this.protocol !== "moonraker" ? html`<input type="hidden" name="initial_camera_source" value=${this.initial}>` : nothing}
      ${this.protocol === "moonraker" ? this.moonraker(printer) : this.local(printer)}
    </fieldset>`;
  }
}

function sharing() {
  return html`<p class="printers-editor-hint">
    Anyone in this workshop who can see this printer can see its camera. Images from USB cameras and URLs you enter
    may be shared as finish photos. Camera addresses aren’t shown to viewers. Changing the printer connection, camera,
    snapshot URL or rotation resets plate calibration and removes its reference photos.
  </p>`;
}
