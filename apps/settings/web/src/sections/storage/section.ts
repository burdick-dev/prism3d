import { type Resource, ResourceController } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { LocalSettingsSection, type SectionSession, SettingsReadError } from "../sign-in/session";
import { type Change, type StorageSettings, save, storageResource } from "./api";
import { clearKeys, type Problem, type Screen, type View } from "./controls";
import { syncPickers } from "./placement";
import { failedSave, member, screen } from "./view";
import "./storage.css";

interface Binding extends SectionSession {
  readonly resource: Resource<StorageSettings>;
}

type State = "idle" | "checking" | "checked" | "saving" | "saved" | "denied";
let nextSection = 0;

export class SettingsStorage extends LocalSettingsSection {
  private readonly fieldPrefix = `storage-${++nextSection}`;
  private readonly reader = new ResourceController<StorageSettings>(this);
  private binding: Binding | undefined;
  private state: State = "idle";
  private problem: Problem | undefined;
  private page: Screen = { kind: "overview" };
  private history: { page: Screen; key: string }[] = [];
  private focusKey: string | undefined;
  private readError: Error | undefined;

  private get projects() {
    return this.settings?.installed.some(({ id }) => id === "projects") ?? false;
  }

  protected override willUpdate() {
    this.bind();
    const value = this.reader.value;
    const error = value?.status === "failed" ? value.error : undefined;
    if (error && error !== this.readError) this.focusKey = "alert";
    this.readError = error;
    if (error instanceof SettingsReadError && [401, 403].includes(error.status)) {
      this.deny();
    } else if (this.state === "checking" && value?.status === "ready" && !value.refreshing) {
      this.state = "checked";
    }
  }

  private bind() {
    if (!this.binding && !this.settings?.visible) return;
    const lease = this.sectionSession(true, "including-ingress");
    const previous = this.binding;
    if (!lease && !previous) return;
    if (lease && previous?.session === lease.session && (previous.resource.owner.id === "projects") === this.projects)
      return;
    this.reset();
    this.binding = lease && { ...lease, resource: storageResource(this.projects) };
    this.reader.use(lease?.runtime, this.binding?.resource);
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.reset();
    this.binding = undefined;
    this.reader.use(undefined, undefined);
  }

  private reset() {
    clearKeys(this);
    this.page = { kind: "overview" };
    this.history = [];
    this.state = "idle";
    this.problem = undefined;
    this.focusKey = undefined;
  }

  private deny() {
    if (this.state === "denied") return;
    this.reset();
    this.reader.use(undefined, undefined);
    this.state = "denied";
    this.focusKey = "alert";
  }

  private get editable() {
    const value = this.reader.value;
    return (
      this.settings?.visible &&
      this.binding &&
      this.binding.session === this.sectionSession(true, "including-ingress")?.session &&
      value?.status === "ready" &&
      !value.refreshing &&
      this.problem?.code !== "conflict" &&
      this.problem?.code !== "unconfirmed" &&
      this.state !== "saving" &&
      this.state !== "denied"
    );
  }

  private open = (page: Screen, key: string) => {
    if (!this.editable) return;
    this.history.push({ page: this.page, key });
    this.page = page;
    this.focusKey = "";
    this.updateDraft();
  };

  private back = () => {
    if (!this.editable) return;
    const previous = this.history.pop();
    if (!previous) return;
    clearKeys(this);
    this.page = previous.page;
    this.focusKey = previous.key;
    this.updateDraft();
  };

  private updateDraft = () => {
    if (!this.editable) return;
    this.state = "idle";
    this.problem = undefined;
    this.requestUpdate();
  };

  private fail = (problem: Problem) => {
    this.problem = problem;
    this.focusKey = "alert";
    this.requestUpdate();
  };

  private check = () => {
    if (!this.settings?.visible || this.state === "saving") return;
    if (this.problem) this.reset();
    this.focusKey = "";
    this.state = "checking";
    this.reader.retry();
    this.requestUpdate();
  };

  private async write(change: Change) {
    const lease = this.binding;
    if (!lease || !this.editable) return;
    this.problem = undefined;
    this.state = "saving";
    this.requestUpdate();
    const status = await save(lease.runtime, lease.resource, change).catch(() => 0);
    if (lease !== this.binding || lease.session !== lease.runtime.session) return;
    if (status === 401 || status === 403) this.deny();
    else if (status === 204) this.saved(change);
    else {
      this.state = "idle";
      this.fail(failedSave(change.action, status));
    }
    this.requestUpdate();
  }

  private saved(change: Change) {
    this.reset();
    this.state = "saved";
    this.focusKey = "";
    if (["rename", "rotate", "warning", "quota"].includes(change.action) && "id" in change && change.id) {
      this.history.push({ page: this.page, key: `location:${change.id}` });
      this.page = { kind: "destination", id: change.id };
    }
  }

  protected override updated() {
    syncPickers(this);
    const focus = this.focusKey;
    this.focusKey = undefined;
    const previous = this.querySelector("[aria-invalid]");
    previous?.removeAttribute("aria-invalid");
    previous?.removeAttribute("aria-describedby");
    const field = this.problem?.field;
    const invalid = field && this.querySelector<HTMLElement>(`[name="${field}"]`);
    if (invalid) {
      invalid.setAttribute("aria-invalid", "true");
      invalid.setAttribute("aria-describedby", `${this.fieldPrefix}-error`);
    }
    if (focus === undefined || !this.settings?.visible) return;
    const trigger = [...this.querySelectorAll<HTMLElement>("[data-key]")].find((el) => el.dataset["key"] === focus);
    const target =
      invalid || trigger || this.querySelector<HTMLElement>('[role="alert"], section, [role="status"][tabindex]');
    target?.focus();
  }

  protected override render() {
    if (!this.settings) return nothing;
    const key = (event: KeyboardEvent) => {
      if (event.key === "Escape" && !event.defaultPrevented) this.back();
    };
    return html`<div id="storage" tabindex="-1" @keydown=${key}>
      ${this.settings.session.access.role === "member" ? member(this.projects) : this.admin()}
    </div>`;
  }

  private admin() {
    const value = this.reader.value;
    if (this.state === "denied") {
      return html`<p role="alert" data-code="denied" tabindex="-1">Storage access changed.
        ${this.settings?.ingressPath ? "Sign in to Home Assistant again to verify access." : "Reload to verify Admin access."}</p>`;
    }
    if (!this.binding || !value) return nothing;
    if (value.status === "failed") {
      return html`
        <p role="alert" tabindex="-1" data-code="read_failed">Storage settings could not be loaded.
          ${this.state === "saved" ? "The change was saved." : ""} Saved readings may be out of date.</p>
        <button type="button" data-action="secondary" @click=${this.check}>Retry</button>
        ${value.data ? this.content(value.data) : nothing}`;
    }
    if (value.status !== "ready") return html`<p role="status" tabindex="-1">Loading storage settings…</p>`;
    return html`${this.notice(value.refreshing)}${this.content(value.data)}`;
  }

  private notice(refreshing = false) {
    const state = refreshing ? "checking" : this.state;
    const messages: Record<State, string> = {
      idle: "",
      denied: "",
      saving: "Saving…",
      checking: "Checking destinations…",
      checked: "Check complete.",
      saved: "Changes saved.",
    };
    if (this.problem)
      return html`<p role="alert" id="${this.fieldPrefix}-error" tabindex="-1" class="banner" data-code=${this.problem.code}>${this.problem.message}</p>`;
    return html`<p role="status" data-state=${state}>${messages[state]}</p>`;
  }

  private content(data: StorageSettings) {
    if (this.problem?.code === "conflict" || this.problem?.code === "unconfirmed") {
      return html`<button type="button" data-action="primary" @click=${this.check}>Reload</button>`;
    }
    const view: View = {
      prefix: this.fieldPrefix,
      data,
      busy: !this.editable,
      open: this.open,
      back: this.back,
      check: this.check,
      update: this.updateDraft,
      save: (change) => void this.write(change),
      fail: this.fail,
    };
    return html`<div class="settings-page-columns">${screen(view, this.page, this.settings?.installed ?? [])}</div>`;
  }
}

customElements.define("settings-storage", SettingsStorage);
