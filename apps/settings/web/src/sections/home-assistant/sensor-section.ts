import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import { LitElement, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { settingsRuntime } from "../../settings-runtime";
import type { Assignment } from "./assignment";
import { type BindingAction, discoveryResource } from "./binding-api";
import { ModalFocus } from "./dialog";
import type { RequestFailure } from "./requests";
import { type Add, completed, type SearchUpdate, type SensorAction, sensorEditor } from "./sensor-editor";
import { notConfigured, type SensorControls, sensorsPanel } from "./sensor-rows";
import { installedOwners, SensorStore } from "./sensor-store";
import type { Discovery, SensorType } from "./sensors";
import { failureOf, sameSession, sessionKey, signInAgain, uniqueId } from "./view";

const empty: Assignment = { choices: {}, target: "" };

class SensorSection extends LitElement {
  static override properties = {
    settings: { attribute: false },
    connection: { attribute: false },
  };

  declare settings: SectionContext | undefined;
  declare connection: SensorControls | undefined;
  private readonly fieldPrefix = uniqueId();
  private readonly stores = { power: new SensorStore(this, "power"), climate: new SensorStore(this, "climate") };
  private readonly devices = new ResourceController<Discovery>(this);
  private readonly modal = new ModalFocus();
  private readonly reported = new WeakSet<Error>();
  private types: SensorType[] = [];
  private discoveryVisit: string | undefined;
  private currentDiscovery: string | undefined;
  private identity = "";
  private action: SensorAction | null = null;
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
    this.types = availableTypes(printers && controls.configured, climate);
    const runtime = this.types.length ? settingsRuntime(this) : undefined;
    for (const type of ["power", "climate"] as const) {
      this.stores[type].use(this.types.includes(type) ? runtime : undefined, printers, controls.configured);
    }
    this.closeUnavailableEditor();
    this.syncDiscovery(runtime);
  }

  private closeUnavailableEditor() {
    if (!this.action || this.types.includes(actionType(this.action))) return;
    this.busy = false;
    this.close();
  }

  private syncDiscovery(runtime: BrowserRuntime | undefined) {
    if (this.currentDiscovery === this.discoveryVisit) return;
    this.currentDiscovery = this.discoveryVisit;
    this.devices.use(runtime, this.discoveryVisit ? discoveryResource(this.discoveryVisit) : undefined);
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
    if (!this.isConnected) return;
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

  private open = (event: Event, action: SensorAction) => {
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
  };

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
    if (!action || !settings || !this.canWrite(settings, type)) return;
    this.busy = true;
    this.actionError = null;
    this.requestUpdate();
    const result = await this.stores[type].write(command);
    if (!this.isConnected || action !== this.action || !sameSession(this.settings, settings)) return;
    this.busy = false;
    if (result.ok) this.closeAfterWrite(completed(action.kind), false);
    else this.writeRefused(settings, action, result.error);
    this.requestUpdate();
  }

  private canWrite(settings: SectionContext, type: SensorType) {
    return !this.busy && settings.visible && settings.session.access.role === "admin" && this.types.includes(type);
  }

  private writeRefused(settings: SectionContext, action: SensorAction, error: RequestFailure) {
    signInAgain(this.ownerDocument, settings, error);
    if (error.status === 409 && action.kind !== "add") this.closeAfterWrite(error.message, true);
    else if (error.status === 409 && action.kind === "add" && error.code === "home_assistant_source_changed") {
      this.restartSearch(action, error.message);
    } else this.actionError = error.message;
  }

  private restartSearch(action: Add, message: string) {
    action.sourceNotice = message;
    action.query = "";
    action.picked = null;
    this.draft = empty;
    this.discoveryVisit = uniqueId();
  }

  protected override render() {
    return sensorsPanel({
      controls: this.connection ?? notConfigured,
      types: this.types,
      stores: this.stores,
      action: this.action,
      notice: this.notice,
      problem: this.problem,
      open: this.open,
      editor: () => this.editor(),
    });
  }

  private editor() {
    if (!this.action) return nothing;
    return sensorEditor({
      id: this.fieldPrefix,
      ingress: !!this.settings?.ingressPath,
      types: this.types,
      stores: this.stores,
      discovery: this.devices.value,
      action: this.action,
      draft: this.draft,
      error: this.actionError,
      busy: this.busy,
      change: this.change,
      cancel: this.close,
      retry: () => this.devices.retry(),
      updateSearch: this.updateSearch,
      write: (type, command) => void this.write(type, command),
    });
  }

  private updateSearch = (action: Add, changes: SearchUpdate) => {
    Object.assign(action, changes);
    if (changes.picked === null) {
      this.draft = empty;
      this.actionError = null;
    }
    this.requestUpdate();
  };
}

function actionType(action: SensorAction) {
  return action.kind === "add" ? action.type : action.sensor.type;
}

function availableTypes(power: boolean, climate: boolean): SensorType[] {
  const types: SensorType[] = [];
  if (power) types.push("power");
  if (climate) types.push("climate");
  return types;
}

customElements.define("settings-ha-sensors", SensorSection);

declare global {
  interface HTMLElementTagNameMap {
    "settings-ha-sensors": SensorSection;
  }
}
