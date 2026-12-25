import { ResourceController } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { settingsRuntime } from "../../settings-runtime";
import {
  type ConnectionAction,
  type ConnectionResult,
  connectionChanged,
  connectionInput,
  connectionMutation,
  type Draft,
  emptyDraft,
  failures,
  type Problem,
  type Saved,
  type Status,
  StatusPoll,
  settingsResource,
  statusResource,
} from "./connection-api";
import { ModalFocus } from "./dialog";
import { type Outcome, outcome, type RequestFailure } from "./requests";
import { automaticConnection, connectionMode, manualConnection, type Removal } from "./section-view";
import { dataOf, failureOf, sameSession, sessionKey, signInAgain, uniqueId } from "./view";
import "./sensor-section";
import "./home-assistant.css";
import "./dialog.css";

export class HomeAssistant extends LitElement {
  static override properties = { settings: { attribute: false } };

  declare settings: SectionContext | undefined;
  private readonly fieldPrefix = uniqueId();
  private readonly connection = new ResourceController<Saved | null>(this);
  private readonly status = new ResourceController<Status>(this);
  private readonly modal = new ModalFocus();
  private sensorSection: HTMLElementTagNameMap["settings-ha-sensors"] | undefined;
  private identity = "";
  private mode: ReturnType<typeof connectionMode>;
  private readonly poll = new StatusPoll();
  private pending: ConnectionAction["kind"] | null = null;
  private draft: Draft = emptyDraft;
  private editing = false;
  private completed: "saved" | "removed" | null = null;
  private error: Problem | null = null;
  private removal: Removal | null = null;
  private focusTarget: "heading" | "url" | null = null;
  private lifetime = 0;
  private lastReadError: Error | null = null;

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.poll.stop();
    this.modal.dispose();
    this.resetEditor();
  }

  protected override willUpdate() {
    if (!this.isConnected) return;
    const settings = this.settings;
    const mode = connectionMode(settings);
    const identity = settings ? sessionKey(settings) : "";
    if (identity === this.identity && mode === this.mode) return;
    this.identity = identity;
    this.mode = mode;
    this.resetEditor();
    this.lastReadError = null;
    const runtime = mode ? settingsRuntime(this) : undefined;
    this.connection.use(runtime, mode === "manual" ? settingsResource : undefined);
    this.status.use(runtime, mode === "automatic" ? statusResource : undefined);
    settings?.reportAvailable(!!mode);
  }

  protected override updated() {
    if (!this.isConnected) return;
    const settings = this.settings;
    const visible = !!this.mode && !!settings?.visible;
    const heading = this.querySelector<HTMLElement>(`#${this.fieldPrefix}-heading`);
    this.modal.sync(this.querySelector(".ha-settings > dialog.ha-confirm-dialog"), visible, heading);
    if (visible && this.focusTarget) {
      this.querySelector<HTMLElement>(`#${this.fieldPrefix}-${this.focusTarget}`)?.focus();
      this.focusTarget = null;
    }
    this.syncPoll(visible);
    const readError = failureOf(this.connection.value);
    if (settings && readError !== this.lastReadError) signInAgain(this.ownerDocument, settings, readError);
    this.lastReadError = readError;
  }

  private syncPoll(visible: boolean) {
    const reader = this.mode === "automatic" ? this.status : this.connection;
    const canRead = this.mode === "automatic" || !!dataOf(this.connection.value);
    this.poll.sync(this.ownerDocument.defaultView, visible && !this.pending && canRead, () => {
      reader.retry();
      this.requestUpdate(); // Refresh relative timestamps even if the status answer is unchanged.
    });
  }

  private resetEditor() {
    this.lifetime++;
    this.clearDraft();
    this.removal = null;
    this.pending = null;
    this.completed = null;
    this.focusTarget = null;
  }

  private clearDraft() {
    this.draft = emptyDraft;
    this.error = null;
    this.editing = false;
  }

  private change = (draft: Partial<Draft>) => {
    this.draft = { ...this.draft, ...draft };
    this.error = null;
    this.requestUpdate();
  };

  private save = () => {
    const body = connectionInput(this.draft, dataOf(this.connection.value));
    if ("code" in body) this.error = body;
    else void this.perform({ kind: "save", body });
    this.requestUpdate();
  };

  private async perform(action: ConnectionAction) {
    const settings = this.writableSettings();
    if (!settings) return;
    const lifetime = this.lifetime;
    this.pending = action.kind;
    this.error = null;
    this.completed = null;
    if (this.removal) this.removal.error = null;
    this.poll.stop();
    this.requestUpdate();
    const runtime = settingsRuntime(this);
    const result = await outcome(() => runtime.mutate(connectionMutation, action), failures[action.kind]);
    if (!this.isConnected || lifetime !== this.lifetime || !sameSession(this.settings, settings)) return;
    this.pending = null;
    this.applyResult(settings, action, result);
    this.requestUpdate();
  }

  private writableSettings() {
    return this.mode === "manual" && this.settings?.visible && !this.pending ? this.settings : undefined;
  }

  private applyResult(settings: SectionContext, action: ConnectionAction, result: Outcome<ConnectionResult>) {
    const operation = result.ok ? result.data : result;
    if (operation.ok) this.finish(action.kind);
    else this.refused(action, operation.error, connectionChanged(operation));
    if (result.ok) this.reportSnapshot(settings, result.data.snapshot);
  }

  private reportSnapshot(settings: SectionContext, snapshot: ConnectionResult["snapshot"]) {
    if (!snapshot || snapshot.ok) return;
    signInAgain(this.ownerDocument, settings, snapshot.error);
    this.error ??= { code: "read_failed", message: `${snapshot.error.message} The status may be out of date.` };
  }

  private finish(action: ConnectionAction["kind"]) {
    if (action === "test") return;
    this.clearDraft();
    this.removal = null;
    this.completed = action === "save" ? "saved" : "removed";
    this.focusTarget = "heading";
  }

  private refused(action: ConnectionAction, error: RequestFailure, changed: boolean) {
    if (this.settings) signInAgain(this.ownerDocument, this.settings, error);
    if (action.kind === "remove" && this.removal && !changed) this.removal.error = error.message;
    else {
      this.removal = null;
      this.error = { code: error.code ?? `${action.kind}_failed`, message: error.message };
    }
  }

  protected override render() {
    const settings = this.settings;
    if (!settings || !this.mode) return nothing;
    const sensors = (configured: boolean, canAdd: boolean, testing: boolean) =>
      this.sensors(settings, configured, canAdd, testing);
    const content =
      this.mode === "automatic"
        ? automaticConnection(this.fieldPrefix, this.status.value, settings.session.access.role === "admin", sensors)
        : manualConnection({
            id: this.fieldPrefix,
            standalone: settings.standaloneFilament,
            value: this.connection.value,
            draft: this.draft,
            editing: this.editing,
            pending: this.pending,
            completed: this.completed,
            error: this.error,
            removal: this.removal,
            sensors,
            retry: () => this.connection.retry(),
            change: this.change,
            save: this.save,
            cancel: () => {
              this.clearDraft();
              this.requestUpdate();
            },
            perform: (action) => void this.perform(action),
            openEditor: (url) => this.openEditor(url),
            openRemoval: (event, revision) => this.openRemoval(event, revision),
            cancelRemoval: () => {
              if (this.pending) return;
              this.removal = null;
              this.requestUpdate();
            },
          });
    return html`<section class="settings-card settings-page-card ha-settings" id="home-assistant" tabindex="-1"
      aria-label="Home Assistant">${content}</section>`;
  }

  private sensors(settings: SectionContext, configured: boolean, canAdd: boolean, testing: boolean) {
    this.sensorSection ??= this.ownerDocument.createElement("settings-ha-sensors");
    this.sensorSection.className = "settings-page-ha-sensor-section";
    this.sensorSection.settings = settings;
    this.sensorSection.connection = { configured, canAdd, testing };
    return this.sensorSection;
  }

  private openEditor(url: string) {
    this.change({ ...emptyDraft, url });
    this.completed = null;
    this.editing = true;
    this.focusTarget = "url";
  }

  private openRemoval(event: Event, revision: string) {
    this.modal.remember(event);
    this.removal = { revision, error: null };
    this.requestUpdate();
  }
}

customElements.define("settings-home-assistant", HomeAssistant);

declare global {
  interface HTMLElementTagNameMap {
    "settings-home-assistant": HomeAssistant;
  }
}
