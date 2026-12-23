import { html, type LitElement, nothing } from "lit";
import {
  type Address,
  type AddressRow,
  addEntry,
  addresses,
  addressLine,
  addressRows,
  type Device,
  deviceLine,
  devices,
  empty,
  hint,
  noDevices,
  pickIntro,
  removeEntry,
  unread,
} from "../../settings/spoolman";
import { Refusal, unchanged, unconfirmed } from "../../settings/transport";
import {
  actions,
  alert,
  button,
  Card,
  CardRead,
  card,
  copyable,
  data,
  failure,
  field,
  formData,
  row,
  submit,
  value,
} from "./card";
import { confirm, syncDialogs } from "./confirm";

export class SpoolmanCard extends Card {
  private readonly addresses: CardRead<Address[]>;
  private readonly devices: CardRead<Device[] | null>;
  private adding: "address" | "tailnet" | null = null;
  private removing: AddressRow | null = null;
  private notice: string | null = null;
  private problem: string | null = null;
  private copied = "";

  constructor(host: LitElement) {
    super(host);
    this.addresses = new CardRead(host, addresses);
    this.devices = new CardRead(host, devices);
  }

  private get allowed() {
    return this.context?.session.access.role === "admin";
  }

  protected bind() {
    this.addresses.bind(this.allowed ? this.runtime : undefined);
    this.devices.bind(this.allowed && !this.context?.ingressPath ? this.runtime : undefined);
    if (!this.allowed) this.reset();
  }

  protected reset() {
    this.adding = null;
    this.removing = null;
    this.notice = null;
    this.problem = null;
    this.copied = "";
  }

  get readError() {
    return failure(this.addresses.value);
  }

  get available() {
    return (
      this.allowed &&
      (this.context?.standaloneFilament ||
        (this.addresses.value?.status !== "not-installed" &&
          !(this.readError instanceof Refusal && this.readError.status === 404)))
    );
  }

  refreshTailnet() {
    this.devices.retry();
    this.addresses.retry();
  }

  render() {
    if (!this.available) return nothing;
    const intro = this.context?.standaloneFilament
      ? "For Moonraker, OctoPrint and other tools that expect a Spoolman server. Anyone at an allowed address can change inventory. Allow specific hosts, not an entire network."
      : "Moonraker, OctoPrint and Home Assistant can use your spools as if this were a Spoolman server. They can't sign in, so only the addresses listed here can reach it, and a browser never can.";
    return card("Spoolman-compatible API", "Workshop", this.body(), intro);
  }

  private body() {
    const entries = data(this.addresses.value);
    return html`
      ${this.readError ? alert(entries ? "Spoolman addresses may be out of date. Reload to try again." : unread) : nothing}
      ${this.removing && entries ? nothing : alert(this.notice)}
      ${entries ? html`${this.listEntries(entries)}${this.editor(data(this.devices.value))}` : nothing}
      ${entries && this.removing ? this.confirmRemove(this.removing) : nothing}
    `;
  }

  private listEntries(entries: Address[]) {
    if (!entries.length)
      return html`<p class="filament-settings-quiet">${this.context?.standaloneFilament ? "No addresses allowed" : empty}</p>`;
    return html`
      ${
        this.context?.ingressPath
          ? html`<p>Use the Spoolman address configured by your administrator, not the Home Assistant sidebar address.</p>`
          : html`<div class="filament-settings-well">
            <p>Give each program this as its Spoolman server. Moonraker and OctoPrint-Spoolman add /api themselves.</p>
            ${copyable("Spoolman server", `${this.context?.returnUrl.origin}/spoolman`, (notice) => {
              this.copied = notice;
              this.update();
            })}
            <p class="filament-settings-quiet" aria-live="polite">${this.copied}</p>
          </div>`
      }
      <div class="filament-settings-rows">
        ${addressRows(entries).map((entry) =>
          row(
            entry.tailnet_device ? `${entry.name} · tailnet device` : entry.name,
            entry.network,
            addressLine(entry),
            button(
              "Remove",
              () => {
                this.removing = entry;
                this.notice = null;
                this.update();
              },
              { secondary: true, disabled: this.busy, name: `Remove ${entry.name}` },
            ),
          ),
        )}
      </div>
    `;
  }

  private edit(mode: typeof this.adding) {
    this.adding = mode;
    this.notice = null;
    this.problem = null;
    this.update();
  }

  private editor(list: Device[] | null | undefined) {
    if (this.adding === "address") return this.addressForm();
    if (this.adding === "tailnet" && list) return this.tailnetPicker(list);
    return actions(
      button("Add an address", () => this.edit("address"), { disabled: this.busy }),
      list ? button("Add from tailnet", () => this.edit("tailnet"), { secondary: true, disabled: this.busy }) : nothing,
    );
  }

  private addressForm() {
    return html`<form @submit=${(event: SubmitEvent) => this.addAddress(event)}>
      <div class="filament-settings-fields">
        ${field("network", "Address")}
        ${field("name", "What it is", 80)}
        <p class="filament-settings-quiet">${
          this.context?.standaloneFilament
            ? "Enter the address of the device that needs access, such as 192.168.1.42."
            : hint
        }</p>
      </div>
      ${alert(this.problem)}
      ${actions(
        submit("Add", this.busy),
        button("Cancel", () => this.edit(null), { secondary: true, disabled: this.busy }),
      )}
    </form>`;
  }

  private addAddress(event: SubmitEvent) {
    const form = formData(event);
    const network = value(form, "network");
    const name = value(form, "name");
    if (!network || !name) {
      this.problem = network ? "Say what is at this address." : "Give the address.";
      this.update();
    } else this.add({ network, name });
  }

  private tailnetPicker(list: Device[]) {
    return html`<div class="filament-settings-fields">
      <p>${pickIntro}</p>
      ${failure(this.devices.value) ? alert("The tailnet devices may be out of date.") : nothing}
      ${
        list.length
          ? html`<div class="filament-settings-rows">
        ${list.map((device) =>
          row(
            device.name,
            device.addresses.join(", "),
            deviceLine(device),
            button(device.listed_as ? "Listed" : "Add", () => this.add({ device: device.id }), {
              secondary: true,
              disabled: this.busy || device.listed_as !== null,
              name: device.listed_as ? `${device.name} is listed` : `Add ${device.name}`,
            }),
          ),
        )}
      </div>`
          : html`<p class="filament-settings-quiet">${noDevices}</p>`
      }
      ${alert(this.problem)}
      ${actions(button("Done", () => this.edit(null), { disabled: this.busy }))}
    </div>`;
  }

  private add(input: { network: string; name: string } | { device: string }) {
    this.problem = null;
    this.notice = null;
    void this.write(
      (runtime) => runtime.mutate(addEntry, input),
      (result) => {
        if (!("device" in input)) this.adding = null;
        if (result === "lost") this.notice = unconfirmed;
      },
      (error) => {
        this.problem = error instanceof Refusal ? error.message : unchanged;
      },
    );
  }

  private confirmRemove(entry: AddressRow) {
    const follow = entry.tailnet_device
      ? `The entry stops following ${entry.name}, which can be added from the tailnet again.`
      : "If Moonraker runs there, it stops reporting the filament it uses until the address is added again.";
    const close = () => {
      syncDialogs(this.host, false);
      this.removing = null;
      this.notice = null;
      this.update();
    };
    return confirm(
      `Remove ${entry.name}?`,
      `Requests from ${entry.network} are refused from now on. ${follow}`,
      "Remove",
      "Removing…",
      this.notice,
      this.busy,
      close,
      () => {
        this.notice = null;
        void this.write(
          (runtime) => runtime.mutate(removeEntry, entry),
          (result) => {
            if (result === "gone") close();
            else if (result === "lost") this.notice = unconfirmed;
            else {
              this.notice = result.message;
            }
          },
          () => {
            this.notice = unchanged;
          },
        );
      },
    );
  }
}
