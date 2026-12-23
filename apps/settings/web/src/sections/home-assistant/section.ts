import { ResourceController } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { settingsRuntime } from "../../settings-runtime";
import {
  type ConnectionAction,
  type ConnectionResult,
  connectionChanged,
  connectionMutation,
  failures,
  type Saved,
  type Status,
  settingsResource,
  statusResource,
} from "./connection-api";
import { connectionForm, connectionState, type Draft, emptyDraft, normalizeUrl, savedSummary } from "./connection-view";
import { confirmation, ModalFocus } from "./dialog";
import { type Outcome, outcome, type RequestFailure } from "./requests";
import { banner, dataOf, failureOf, sessionKey, signInAgain, uniqueId } from "./view";
import "./sensor-section";
import "./home-assistant.css";

type Problem = { code: string; message: string };
const pollMs = 10_000;

export class HomeAssistant extends LitElement {
  static override properties = { settings: { attribute: false } };

  declare settings: SectionContext | undefined;
  private readonly fieldPrefix = uniqueId();
  private readonly connection = new ResourceController<Saved | null>(this);
  private readonly status = new ResourceController<Status>(this);
  private readonly modal = new ModalFocus();
  private sensorSection: HTMLElementTagNameMap["settings-ha-sensors"] | undefined;
  private identity = "";
  private supported = false;
  private stopPoll: (() => void) | undefined;
  private pending: ConnectionAction["kind"] | null = null;
  private draft: Draft = emptyDraft;
  private editing = false;
  private completed: "saved" | "removed" | null = null;
  private error: Problem | null = null;
  private removal: { revision: string; error: string | null } | null = null;
  private focusTarget: "heading" | "address" | null = null;
  private lifetime = 0;
  private lastReadError: Error | null = null;

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.stopPolling();
    this.lifetime++;
    this.modal.dispose();
    this.clearDraft();
    this.removal = null;
    this.pending = null;
    this.completed = null;
    this.focusTarget = null;
  }

  protected override willUpdate() {
    if (!this.isConnected) return;
    const settings = this.settings;
    const supported = !!(settings?.climate && (settings.ingressPath || settings.session.access.role === "admin"));
    const identity = settings && supported ? sessionKey(settings) : "";
    if (identity === this.identity && supported === this.supported) return;
    this.identity = identity;
    this.lifetime++;
    this.supported = supported;
    this.clearDraft();
    this.removal = null;
    this.pending = null;
    this.lastReadError = null;
    this.completed = null;
    this.focusTarget = null;
    const runtime = supported ? settingsRuntime(this) : undefined;
    this.connection.use(runtime, settings?.ingressPath ? undefined : settingsResource);
    this.status.use(runtime, settings?.ingressPath ? statusResource : undefined);
    settings?.reportAvailable(supported);
  }

  protected override updated() {
    const settings = this.settings;
    const visible = this.supported && !!settings?.visible;
    this.modal.sync(this.querySelector(".ha-settings > dialog.ha-confirm-dialog"), visible, this.heading());
    if (visible && this.focusTarget) {
      (this.focusTarget === "address"
        ? this.querySelector<HTMLInputElement>(`#${this.fieldPrefix}-url`)
        : this.heading()
      )?.focus();
      this.focusTarget = null;
    }
    this.syncPoll(visible);
    const readError = failureOf(this.connection.value);
    if (settings && readError !== this.lastReadError) signInAgain(this.ownerDocument, settings, readError);
    this.lastReadError = readError;
  }

  private heading() {
    return this.querySelector<HTMLHeadingElement>(`#${this.fieldPrefix}-heading`);
  }

  private stopPolling() {
    this.stopPoll?.();
    this.stopPoll = undefined;
  }

  private syncPoll(visible: boolean) {
    const ingress = !!this.settings?.ingressPath;
    const reader = ingress ? this.status : this.connection;
    const shouldPoll = visible && !this.pending && (ingress || !!dataOf(this.connection.value));
    if (!shouldPoll) this.stopPolling();
    const view = this.ownerDocument.defaultView;
    if (!shouldPoll || this.stopPoll || !view) return;
    const timer = view.setInterval(() => {
      if (!view.document.hidden && this.settings?.visible && !this.pending) {
        reader.retry();
        this.requestUpdate(); // Refresh relative timestamps even if the status answer is unchanged.
      }
    }, pollMs);
    this.stopPoll = () => view.clearInterval(timer);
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

  private canKeep(saved: Saved | null | undefined) {
    const address = normalizeUrl(this.draft.url);
    return !!saved && (!address || normalizeUrl(saved.url) === address);
  }

  private save = () => {
    const url = normalizeUrl(this.draft.url);
    const token = this.draft.token.trim();
    const keep = this.canKeep(dataOf(this.connection.value)) && !this.draft.replacing;
    if (!url) {
      this.error = {
        code: "url_invalid",
        message: "Enter an HTTP or HTTPS Home Assistant URL without credentials, a query, or a fragment.",
      };
    } else if (!keep && !token) {
      this.error = { code: "token_missing", message: "Enter a Home Assistant access token." };
    } else {
      void this.perform({ kind: "save", body: keep ? { url } : { url, token } });
    }
    this.requestUpdate();
  };

  private async perform(action: ConnectionAction) {
    const settings = this.settings;
    if (!settings?.visible || settings.ingressPath || settings.session.access.role !== "admin" || this.pending) return;
    const lifetime = this.lifetime;
    this.pending = action.kind;
    this.error = null;
    this.completed = null;
    if (this.removal) this.removal.error = null;
    this.stopPolling();
    this.requestUpdate();
    const runtime = settingsRuntime(this);
    const result = await outcome(() => runtime.mutate(connectionMutation, action), failures[action.kind]);
    if (
      !this.isConnected ||
      lifetime !== this.lifetime ||
      !this.settings ||
      sessionKey(this.settings) !== sessionKey(settings)
    )
      return;
    this.pending = null;
    this.applyResult(this.settings, action, result);
    this.requestUpdate();
  }

  private applyResult(settings: SectionContext, action: ConnectionAction, result: Outcome<ConnectionResult>) {
    if (result.ok && result.data.ok) this.finish(action.kind);
    else {
      const failure = result.ok ? result.data : result;
      if (!failure.ok) this.refused(action, failure.error, connectionChanged(failure));
    }
    const snapshot = result.ok ? result.data.snapshot : undefined;
    if (snapshot && !snapshot.ok) {
      signInAgain(this.ownerDocument, settings, snapshot.error);
      if (!this.error)
        this.error = { code: "read_failed", message: `${snapshot.error.message} The status may be out of date.` };
    }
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
    if (!settings || !this.supported) return nothing;
    return html`<section class="settings-card settings-page-card ha-settings" aria-label="Home Assistant">
      ${settings.ingressPath ? this.automatic(settings) : this.manual(settings)}
    </section>`;
  }

  private header(title: string, statusId?: string, description?: string) {
    return html`<header class="section-head settings-page-card-head">
      <div class="settings-heading-row settings-page-heading-row">
        <h2 class="settings-page-card-title" id=${`${this.fieldPrefix}-heading`} tabindex="-1" aria-describedby=${statusId ?? nothing}>${title}</h2>
        <span class="settings-scope settings-page-scope">Workshop</span>
      </div>
      ${description ? html`<p class="settings-page-ha-description">${description}</p>` : nothing}
    </header>`;
  }

  private automatic(settings: SectionContext) {
    const status = dataOf(this.status.value) ?? {
      state: this.status.value?.status === "failed" ? "disconnected" : "checking",
    };
    const admin = settings.session.access.role === "admin";
    return html`${this.header("Home Assistant")}
      <div class="ha-app-status settings-page-ha-app-status" role="status" data-state=${status.state}>
        ${connectionState(status, true)}
        ${
          status.state === "disconnected"
            ? html`<p class="settings-page-ha-status-copy">Your inventory keeps working. Climate and dryer meter readings come back when Home Assistant answers.</p>`
            : nothing
        }
        ${status.state === "not_connected" ? html`<p class="settings-page-ha-status-copy">${appHelp(admin)}</p>` : nothing}
      </div>
      <p class="ha-identity settings-page-ha-identity">${appIdentity(admin)}</p>
      ${admin ? this.sensors(settings, true, status.state === "connected", status.state === "checking") : nothing}`;
  }

  private manual(settings: SectionContext) {
    const saved = dataOf(this.connection.value);
    const shown = this.editing ? null : saved;
    const statusId = `${this.fieldPrefix}-status`;
    return html`
      ${this.header(
        this.editing ? "Edit Home Assistant connection" : "Home Assistant",
        shown ? statusId : undefined,
        connectionDescription(this.editing, settings.standaloneFilament),
      )}
      ${this.manualBody(settings, saved, statusId)}
      ${this.removal && this.renderRemoval(settings)}`;
  }

  private manualBody(settings: SectionContext, saved: Saved | null | undefined, statusId: string) {
    const problem = failureOf(this.connection.value);
    if (saved === undefined) return this.readMessage(problem);
    const notice = this.notice(problem);
    if (saved && !this.editing) {
      const state = saved.status.state;
      return html`${savedSummary({
        saved,
        statusId,
        notice,
        standalone: settings.standaloneFilament,
        busy: this.pending !== null,
        testing: this.pending === "test",
        test: () => void this.perform({ kind: "test", url: saved.url }),
        edit: () => this.openEditor(saved.url),
        remove: (event) => this.openRemoval(event, saved.revision),
      })}
      ${this.sensors(settings, true, !problem && (state === "connected" || state === "unchecked"), !!this.pending || state === "checking")}`;
    }
    return html`${connectionForm({
      id: this.fieldPrefix,
      draft: this.draft,
      editing: this.editing,
      busy: this.pending !== null,
      notice,
      canKeep: this.canKeep(saved),
      change: this.change,
      save: this.save,
      cancel: () => {
        this.clearDraft();
        this.requestUpdate();
      },
    })}${this.editing ? nothing : this.sensors(settings, false, false, false)}`;
  }

  private sensors(settings: SectionContext, configured: boolean, canAdd: boolean, testing: boolean) {
    this.sensorSection ??= this.ownerDocument.createElement("settings-ha-sensors");
    const section = this.sensorSection;
    section.className = "settings-page-ha-sensor-section";
    section.settings = settings;
    section.connection = { configured, canAdd, testing };
    return section;
  }

  private readMessage(error: Error | null) {
    if (!error) return html`<p class="quiet" role="status">Loading Home Assistant settings…</p>`;
    return html`<div class="ha-panel settings-page-ha-panel">
      ${banner(error.message, "read_failed")}
      <button type="button" class="secondary settings-page-ha-secondary" @click=${() => this.connection.retry()}>Retry</button>
    </div>`;
  }

  private notice(problem: Error | null) {
    const stale = problem && `${problem.message} The status may be out of date.`;
    const message = [this.error?.message, stale].filter(Boolean).join(" ");
    if (message) return banner(message, this.error?.code ?? "read_failed");
    return this.completed ? html`<p role="status">Connection ${this.completed}.</p>` : nothing;
  }

  private openEditor(url: string) {
    this.change({ ...emptyDraft, url });
    this.completed = null;
    this.editing = true;
    this.focusTarget = "address";
  }

  private openRemoval(event: Event, revision: string) {
    this.modal.remember(event);
    this.removal = { revision, error: null };
    this.requestUpdate();
  }

  private renderRemoval(settings: SectionContext) {
    const removal = this.removal;
    if (!removal) return nothing;
    const product = settings.standaloneFilament ? "Filament" : "Prism3D";
    return confirmation(
      `${this.fieldPrefix}-remove`,
      "Remove connection",
      `Remove the saved Home Assistant address and token from ${product}? Nothing is changed in Home Assistant.`,
      this.pending === "remove",
      removal.error,
      () => {
        if (this.pending) return;
        this.removal = null;
        this.requestUpdate();
      },
      () => void this.perform({ kind: "remove", revision: removal.revision }),
    );
  }
}

function connectionDescription(editing: boolean, standalone: boolean) {
  if (editing) {
    return "Change the address or replace the token. The saved connection stays in use until the new one passes its test.";
  }
  return standalone
    ? "Connect Home Assistant to show climate and dryer meter readings in Filament places."
    : "Connect Home Assistant to find workshop sensors.";
}

function appHelp(admin: boolean) {
  return admin
    ? "Check the Filament App configuration in Home Assistant. There is nothing to enter here."
    : "Ask a Home Assistant administrator to check the Filament App configuration. There is nothing to enter here.";
}

function appIdentity(admin: boolean) {
  return admin
    ? "Home Assistant manages sign-in. Home Assistant administrators are Filament Admins; other authorized users are Members."
    : "Home Assistant manages sign-in. You are a Member here. A Home Assistant administrator decides who can open Filament.";
}

customElements.define("settings-home-assistant", HomeAssistant);

declare global {
  interface HTMLElementTagNameMap {
    "settings-home-assistant": HomeAssistant;
  }
}
