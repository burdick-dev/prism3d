import type { BrowserRuntime, ReadValue, Resource } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { keyed } from "lit/directives/keyed.js";
import { printersOwner } from "../../../fleet-data/resources";
import { responseBody } from "../requests";
import { answer, button, inputValue } from "../view";
import type { CameraTest } from "./check";

type Device = { id: string; name: string };

function device(value: unknown): value is Device {
  return (
    value !== null &&
    typeof value === "object" &&
    "id" in value &&
    typeof value.id === "string" &&
    Boolean(value.id) &&
    "name" in value &&
    typeof value.name === "string"
  );
}

const devicesResource: Resource<Device[]> = {
  owner: { id: printersOwner.id },
  key: ["usb-cameras"],
  staleTime: 0,
  async read({ request }) {
    const response = await request("usb-cameras");
    if (!response.ok) throw new Error("Could not load USB cameras");
    const { devices } = await responseBody(response);
    if (!Array.isArray(devices) || !devices.every(device)) throw new Error("Invalid USB camera list");
    return devices;
  },
};

export class UsbDevices {
  private read: ReturnType<BrowserRuntime["watch"]> | undefined;
  private value: ReadValue<Device[]> | undefined;
  private fetching = false;

  constructor(
    private readonly runtime: BrowserRuntime,
    private readonly update: () => void,
  ) {}

  use(visible: boolean) {
    if (visible && !this.read) {
      this.read = this.runtime.watch(devicesResource, (value) => {
        this.value = value;
        this.fetching = value.status === "loading";
        this.update();
      });
    } else if (!visible && this.read) {
      this.read.unsubscribe();
      this.read = this.value = undefined;
      this.fetching = false;
    }
  }

  render(id: string, saved: string, choose: (source: string) => void, test: CameraTest) {
    const data = answer(this.value);
    const available = data?.some((device) => device.id === id) ?? false;
    const missing = Boolean(saved && !data?.some((device) => device.id === saved));
    const selection = id === saved || available ? id : "";
    return html`<div class="printers-editor-camera-custom" aria-live="polite">
      <label class="printers-editor-field">USB device
        <select class="printers-editor-input" name="usb_id" required @change=${(event: Event) => choose(`usb:${inputValue(event)}`)}>
          ${keyed(
            selection,
            html`<option value="" disabled ?selected=${!selection}>Choose a camera</option>
          ${missing ? html`<option value=${saved} ?selected=${selection === saved}>Saved USB camera</option>` : nothing}
          ${data?.map(({ id, name }) => html`<option value=${id} ?selected=${selection === id}>${name}</option>`)}`,
          )}
        </select>
      </label>
      ${button("Refresh", () => this.read?.retry(), this.fetching, "link")}
      ${this.fetching ? html`<p class="printers-editor-hint" role="status">Looking for USB cameras…</p>` : nothing}
      ${
        this.value?.status === "failed"
          ? html`<p class="printers-editor-hint" role="alert" data-error="usb_devices">Could not load USB cameras. The list may be out of date. Try Refresh.</p>`
          : nothing
      }
      ${data ? deviceNotice(!data.length, missing && id === saved, Boolean(id && !selection)) : nothing}
      ${test.render(available ? { source: "usb", usb_id: id } : undefined)}
    </div>`;
  }
}

function deviceNotice(empty: boolean, missing: boolean, invalid: boolean) {
  if (missing)
    return html`<p class="printers-editor-hint">The saved USB camera is unavailable. Prism3D will keep it unless you choose another source.</p>`;
  if (invalid)
    return html`<p class="printers-editor-hint">The selected USB camera is unavailable. Reconnect it or choose another.</p>`;
  return empty
    ? html`<p class="printers-editor-hint">No USB cameras found. Check the camera on the host. For Docker, map it into the container and recreate the printer service before refreshing.</p>`
    : nothing;
}
