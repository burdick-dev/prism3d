import { ResourceController } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { settingsRuntime } from "../../settings-runtime";
import { type Assignment, assignment } from "./assignment";
import { type BindingAction, discoveryResource, type Link } from "./binding-api";
import { confirmation, dialog, ModalFocus } from "./dialog";
import { editDevice, search, unavailableEdit } from "./discovery-view";
import { sensorRows } from "./sensor-rows";
import { type SavedSensor, SensorStore } from "./sensor-store";
import { type Device, type Discovery, type SensorType, type Source, sensorTypes } from "./sensors";
import { banner, dataOf, failureOf, sessionKey, signInAgain, uniqueId } from "./view";

const empty: Assignment = { choices: {}, target: "" };
const notConfigured = { configured: false, canAdd: false, testing: false };
type Controls = typeof notConfigured;
type Add = {
  kind: "add";
  type: SensorType;
  query: string;
  picked: { device: Device; source: Source } | null;
  sourceNotice: string | null;
};
type Action = Add | { kind: "edit" | "remove"; sensor: SavedSensor };

class SensorSection extends LitElement {
  static override properties = {
    settings: { attribute: false },
    connection: { attribute: false },
  };

  declare settings: SectionContext | undefined;
  declare connection: Controls | undefined;
  private readonly fieldPrefix = uniqueId();
  private readonly stores = { power: new SensorStore(this, "power"), climate: new SensorStore(this, "climate") };
  private readonly devices = new ResourceController<Discovery>(this);
  private readonly modal = new ModalFocus();
  private readonly reported = new WeakSet<Error>();
  private types: SensorType[] = [];
  private discoveryVisit: string | undefined;
  private currentDiscovery: string | undefined;
  private identity = "";
  private action: Action | null = null;
  private draft = empty;
  private busy = false;
  private notice: string | null = null;
  private problem: string | null = null;
  private actionError: string | null = null;

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.modal.dispose();
    this.busy = false;
    this.resetEditor();
  }

  protected override willUpdate() {
    if (!this.isConnected) return;
    const settings = this.settings;
    const controls = this.connection ?? notConfigured;
    const { printers, climate } = installedOwners(settings);
    this.resetSession(settings ? sessionKey(settings) : "");
    this.types = [];
    if (printers && controls.configured) this.types.push("power");
    if (climate) this.types.push("climate");
    const runtime = this.types.length ? settingsRuntime(this) : undefined;
    for (const type of ["power", "climate"] as const) {
      this.stores[type].use(this.types.includes(type) ? runtime : undefined, printers, controls.configured);
    }
    if (this.action && !this.types.includes(actionType(this.action))) {
      this.busy = false;
      this.close();
    }
    if (this.currentDiscovery !== this.discoveryVisit) {
      this.currentDiscovery = this.discoveryVisit;
      this.devices.use(runtime, this.discoveryVisit ? discoveryResource(this.discoveryVisit) : undefined);
    }
  }

  private resetSession(identity: string) {
    if (identity === this.identity) return;
    this.identity = identity;
    this.notice = null;
    this.problem = null;
    this.busy = false;
    this.close();
  }

  protected override updated() {
    const settings = this.settings;
    this.modal.sync(
      this.querySelector("dialog"),
      !!settings?.visible,
      this.querySelector<HTMLButtonElement>(".ha-add-sensor:not(:disabled)") ?? this.querySelector("h3"),
    );
    if (!settings || settings.ingressPath) return;
    for (const type of this.types) {
      this.checkReadFailure(failureOf(this.stores[type].bindings.value));
      this.checkReadFailure(failureOf(this.stores[type].destinations.value));
    }
    this.checkReadFailure(failureOf(this.devices.value));
  }

  private checkReadFailure(error: Error | null) {
    if (!this.settings || !error || this.reported.has(error)) return;
    this.reported.add(error);
    signInAgain(this.ownerDocument, this.settings, error);
  }

  private open(event: Event, action: Action) {
    this.modal.remember(event);
    this.action = action;
    this.discoveryVisit = action.kind === "remove" ? undefined : uniqueId();
    this.problem = null;
    this.notice = null;
    this.actionError = null;
    this.draft =
      action.kind === "edit"
        ? { choices: action.sensor.binding.entities, target: action.sensor.binding.target }
        : empty;
    this.requestUpdate();
  }

  private close = () => {
    if (this.busy) return;
    this.resetEditor();
    this.requestUpdate();
  };

  private resetEditor() {
    this.action = null;
    this.discoveryVisit = undefined;
    this.actionError = null;
    this.draft = empty;
  }

  private closeAfterWrite(message: string, conflict: boolean) {
    if (conflict || this.action?.kind === "remove") this.modal.preferFallback();
    this.close();
    if (conflict) this.problem = message;
    else this.notice = message;
  }

  private change = ({ choices, target }: Partial<Assignment>) => {
    this.draft = { choices: { ...this.draft.choices, ...choices }, target: target ?? this.draft.target };
    this.actionError = null;
    this.requestUpdate();
  };

  private async write(type: SensorType, command: BindingAction) {
    const { action, settings } = this;
    if (
      !action ||
      this.busy ||
      !settings?.visible ||
      settings.session.access.role !== "admin" ||
      !this.types.includes(type)
    )
      return;
    this.busy = true;
    this.actionError = null;
    this.requestUpdate();
    const result = await this.stores[type].write(command);
    if (
      !this.isConnected ||
      action !== this.action ||
      !this.settings ||
      sessionKey(this.settings) !== sessionKey(settings)
    )
      return;
    this.busy = false;
    if (result.ok) this.closeAfterWrite(completed(action.kind), false);
    else {
      signInAgain(this.ownerDocument, this.settings, result.error);
      if (result.error.status === 409 && action.kind !== "add") this.closeAfterWrite(result.error.message, true);
      else if (
        result.error.status === 409 &&
        result.error.code === "home_assistant_source_changed" &&
        action.kind === "add"
      ) {
        this.restartSearch(action, result.error.message);
      } else this.actionError = result.error.message;
    }
    this.requestUpdate();
  }

  private restartSearch(action: Add, message: string) {
    action.sourceNotice = message;
    action.query = "";
    action.picked = null;
    this.draft = empty;
    this.discoveryVisit = uniqueId();
  }

  protected override render() {
    const { configured, canAdd, testing } = this.connection ?? notConfigured;
    const feedback = this.notice
      ? html`<p role="status">${this.notice}</p>`
      : this.problem
        ? banner(this.problem)
        : nothing;
    if (!this.types.length || (!configured && !this.stores.climate.hasBindings && !this.action)) return feedback;
    const first = this.types[0];
    return html`<section class="ha-sensors settings-page-ha-sensors" aria-label="Sensors">
      <div class="ha-row settings-page-ha-row">
        <h3 class="settings-page-ha-sensor-heading" tabindex="-1">Sensors</h3>
        ${
          canAdd && first
            ? html`<button class="ha-add-sensor settings-page-ha-primary" type="button" ?disabled=${testing}
              @click=${(event: Event) => this.open(event, { kind: "add", type: first, query: "", picked: null, sourceNotice: null })}>
              Add sensor
            </button>`
            : nothing
        }
      </div>
      ${feedback}
      ${this.types.map((type) =>
        sensorRows({
          store: this.stores[type],
          configured,
          testing,
          open: (event, kind, sensor) => this.open(event, { kind, sensor }),
        }),
      )}
      ${this.editor()}
    </section>`;
  }

  private editor() {
    const action = this.action;
    if (!action) return nothing;
    if (action.kind === "add") return this.add(action);
    const { sensor } = action;
    if (action.kind === "edit") return this.edit(sensor);
    return confirmation(
      `${this.fieldPrefix}-remove`,
      "Remove sensor",
      `Unlink ${sensor.binding.deviceName} from ${sensor.destination}? The device in Home Assistant is not changed.`,
      this.busy,
      this.actionError,
      this.close,
      () => void this.write(sensor.type, { kind: "remove", binding: sensor.binding }),
    );
  }

  private add(action: Add) {
    const { picked } = action;
    const source = dataOf(this.devices.value)?.source;
    const title = picked ? "Choose compatible entities" : "Find a Home Assistant device";
    return dialog(
      `${this.fieldPrefix}-add`,
      title,
      "dialog",
      this.close,
      html`
      <p>${addInstructions(!!picked, this.types.includes("power"))}</p>
      <div class="ha-panel settings-page-ha-panel">
        <h3 class="settings-page-ha-sensor-heading">Add sensor</h3>
        ${action.sourceNotice ? banner(action.sourceNotice) : nothing}
        ${!this.settings?.ingressPath && source ? html`<p class="hint settings-page-ha-hint">Home Assistant: <span>${source}</span></p>` : nothing}
        ${this.types.length > 1 ? this.typePicker(action) : nothing}
        ${picked ? this.assignment(action.type, picked.device, picked.source, undefined, () => this.unpick(action)) : this.search(action)}
      </div>
      ${picked ? nothing : html`<p class="hint settings-page-ha-hint">Each result groups readings from one device. Only compatible entities appear in the next step.</p>`}
    `,
    );
  }

  private typePicker(action: Add) {
    return html`<fieldset class="chips settings-page-ha-chips" aria-label="Sensor type" ?disabled=${this.busy}>
      ${this.types.map(
        (
          type,
        ) => html`<button type="button" class=${`chip settings-page-ha-chip${type === action.type ? " current" : ""}`}
        aria-pressed=${type === action.type}
        @click=${() => {
          if (type === action.type) return;
          action.type = type;
          this.unpick(action);
        }}>${sensorTypes[type].label}</button>`,
      )}
    </fieldset>`;
  }

  private search(action: Add) {
    return html`${search({
      id: `${this.fieldPrefix}-search`,
      type: action.type,
      query: action.query,
      value: this.devices.value,
      retry: () => this.devices.retry(),
      onQuery: (query) => {
        action.query = query;
        this.requestUpdate();
      },
      onPick: (device, { source, source_id }) => {
        action.picked = { device, source: { source, source_id } };
        action.sourceNotice = null;
        this.requestUpdate();
      },
    })}
    <div class="actions settings-page-ha-actions"><button type="button" class="secondary settings-page-ha-secondary" @click=${this.close}>Cancel</button></div>`;
  }

  private unpick(action: Add) {
    action.picked = null;
    this.draft = empty;
    this.actionError = null;
    this.requestUpdate();
  }

  private edit(sensor: SavedSensor) {
    const result = editDevice(sensor, this.devices.value);
    return dialog(
      `${this.fieldPrefix}-edit`,
      "Edit sensor",
      "dialog",
      this.close,
      html`
      <p>Change the readings assigned to this device and destination.</p>
      <div class="ha-panel settings-page-ha-panel">
        ${
          result.kind === "ready"
            ? this.assignment(sensor.type, result.device, result.discovery, sensor)
            : unavailableEdit(sensor, result, () => this.devices.retry(), this.close)
        }
      </div>
    `,
    );
  }

  private assignment(type: SensorType, device: Device, source: Source, edit?: SavedSensor, back?: () => void) {
    return assignment({
      id: this.fieldPrefix,
      device,
      source,
      store: this.stores[type],
      draft: this.draft,
      error: this.actionError,
      busy: this.busy,
      ...(edit ? { edit } : {}),
      ...(back ? { back } : {}),
      change: this.change,
      cancel: this.close,
      save: (link: Link) => void this.write(type, { kind: "save", link }),
    });
  }
}

function actionType(action: Action) {
  return action.kind === "add" ? action.type : action.sensor.type;
}

function installedOwners(settings: SectionContext | undefined) {
  if (settings?.session.access.role !== "admin") return { printers: false, climate: false };
  const { installed, ingressPath, standaloneFilament, climate } = settings;
  return {
    printers: !ingressPath && !standaloneFilament && installed.some(({ id }) => id === "printers"),
    climate: climate && installed.some(({ id }) => id === "filament"),
  };
}

function completed(kind: Action["kind"]) {
  switch (kind) {
    case "add":
      return "Sensor added.";
    case "edit":
      return "Sensor updated.";
    case "remove":
      return "Sensor removed.";
    default:
      return kind satisfies never;
  }
}

function addInstructions(picked: boolean, printers: boolean) {
  if (picked) return "Choose the readings to use and where they belong.";
  return printers
    ? "Choose a sensor type, then search compatible devices by name or area."
    : "Select a Home Assistant device to see its measurements. Climate and dryer meter readings can come from different devices.";
}

customElements.define("settings-ha-sensors", SensorSection);

declare global {
  interface HTMLElementTagNameMap {
    "settings-ha-sensors": SensorSection;
  }
}
