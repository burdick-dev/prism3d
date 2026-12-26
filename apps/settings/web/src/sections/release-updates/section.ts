import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { learnMore } from "../../../../../../shared/web/src/help/controls";
import { settingsHelp } from "../../../manifest.json";
import { LocalSettingsSection, type SectionSession, SettingsReadError } from "../sign-in/session";
import { type Action, changeReleases, type Outcome, type ReleaseSettings, type Result, releases } from "./api";
import { checks, consent, off, toggle } from "./view";

type State = "idle" | "consent" | "cleared" | "check-failed" | "save-failed" | "denied" | Action;

// Age out notices even when the tab stays open across the server's seven-day boundary.
const NOTICE_LIFETIME_MS = 7 * 24 * 60 * 60 * 1000;

export class SettingsReleaseUpdates extends LocalSettingsSection {
  private readonly releases = new ResourceController<ReleaseSettings>(this);
  private lease: SectionSession | undefined;
  private state: State = "idle";
  private expiry: ReturnType<typeof setTimeout> | undefined;

  protected override willUpdate() {
    this.bind();
    clearTimeout(this.expiry);
    const value = this.releases.value;
    if (value?.status !== "ready" && value?.status !== "failed") return;
    const result = value.data?.result;
    if (!result) return;
    const delay = remaining(result);
    if (delay > 0) this.expiry = setTimeout(() => this.requestUpdate(), delay);
  }

  private bind() {
    const lease = this.sectionSession(true);
    if (!this.settings?.visible && !this.lease) return;
    if (lease?.session === this.lease?.session && lease?.runtime === this.lease?.runtime) return;
    this.lease = lease;
    this.state = "idle";
    this.releases.use(lease?.runtime, lease ? releases : undefined);
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    clearTimeout(this.expiry);
    this.lease = undefined;
    this.releases.use(undefined, undefined);
  }

  private get busy() {
    return this.state === "enable" || this.state === "disable" || this.state === "check";
  }

  private get editable() {
    const value = this.releases.value;
    if (value?.status !== "ready" || value.refreshing || this.busy || this.state === "denied") return undefined;
    if (!this.settings?.visible || !this.isCurrent(this.lease)) return undefined;
    return value.data;
  }

  private toggle = () => {
    const data = this.editable;
    if (!data?.installed) return;
    if (data.enabled) return void this.write("disable");
    this.state = this.state === "consent" ? "idle" : "consent";
    this.requestUpdate();
  };

  private cancel = () => {
    if (this.busy) return;
    this.state = "idle";
    this.requestUpdate();
    this.querySelector<HTMLButtonElement>(".switch")?.focus();
  };

  private async write(action: Action) {
    const lease = this.lease;
    const data = this.editable;
    if (!lease || !data?.installed) return;
    if (action === "enable" ? data.enabled || this.state !== "consent" : !data.enabled) return;
    this.state = action;
    this.requestUpdate();
    const result = await lease.runtime.mutate(changeReleases, action).catch(() => undefined);
    if (lease !== this.lease || !this.isCurrent(lease)) return;
    this.state = afterWrite(action, result?.kind);
    this.requestUpdate();
  }

  protected override render() {
    if (!this.settings) return nothing;
    return html`<section class="settings-page-card" id="release-updates" tabindex="-1" aria-label="Release updates">
      <header class="settings-page-card-head">
        <div class="settings-page-heading-row">
          <h2 class="settings-page-card-title">Release updates</h2>
          <span class="settings-page-scope">Workshop</span>
        </div>
        ${learnMore(settingsHelp["release-updates"], this.helpLabel())}
      </header>
      <div class="settings-page-release-body">${this.content()}</div>
    </section>`;
  }

  private helpLabel() {
    const value = this.releases.value;
    if (value?.status !== "ready" || this.state === "denied") return "Learn more";
    const { installed, enabled, result } = value.data;
    return installed && enabled && !result ? "What is requested" : "Learn more";
  }

  private content() {
    if (this.settings?.ingressPath) {
      return html`<p class="settings-page-release-muted" data-state="supervisor">Home Assistant handles updates for this App.</p>`;
    }
    if (this.settings?.session.access.role === "member") {
      return html`${toggle(null)}<p class="settings-page-release-muted">Only an Admin can change this or check for new releases.</p>`;
    }
    return this.adminContent();
  }

  private adminContent() {
    const value = this.releases.value;
    if (!this.lease || !value) return nothing;
    if (this.state === "denied") return this.denied();
    if (value.status === "failed") return this.failedRead(value.error, value.data);
    if (value.status === "ready") return this.controls(value.data);
    return html`<p role="status" data-state="loading">Loading release settings…</p>`;
  }

  private denied() {
    return html`<p role="alert" data-code="denied">Admin access is required. Reload to verify your access.</p>`;
  }

  private failedRead(error: Error, data: ReleaseSettings | undefined) {
    if (error instanceof SettingsReadError && [401, 403].includes(error.status)) return this.denied();
    return html`
      <div class="settings-page-release-row">
        <p role="alert" data-code="read_failed">Could not load release settings. Saved results may be out of date.</p>
        <button type="button" class="settings-page-release-action secondary" @click=${() => this.releases.retry()}>Retry</button>
      </div>
      ${data ? this.controls(data) : nothing}`;
  }

  private controls({ installed, enabled, result }: ReleaseSettings) {
    if (!installed) {
      return html`<p class="settings-page-release-muted" data-state="unpublished">Release checks are not available for unpublished builds.</p>`;
    }
    const busy = !this.editable;
    const check = this.state === "check" ? "checking" : this.state === "check-failed" ? "failed" : "idle";
    const visible = result && remaining(result) <= 0 ? { ...result, stale: true, update: null } : result;
    return html`
      ${toggle(enabled, busy, this.toggle)}
      ${this.state === "save-failed" ? html`<p role="alert" data-code="save_failed">Could not confirm the change. Try again.</p>` : nothing}
      ${enabled ? checks(installed, visible, check, busy, () => void this.write("check"), !!this.settings?.standaloneFilament) : this.optIn(busy)}`;
  }

  private optIn(busy: boolean) {
    return this.state === "consent" || this.state === "enable"
      ? consent(busy, () => void this.write("enable"), this.cancel)
      : off(this.state === "cleared");
  }
}

customElements.define("settings-release-updates", SettingsReleaseUpdates);

function remaining(result: Result) {
  if (result.stale) return 0;
  return Math.min(NOTICE_LIFETIME_MS, Date.parse(result.checked_at) + NOTICE_LIFETIME_MS - Date.now());
}

function afterWrite(action: Action, outcome: Outcome["kind"] | undefined): State {
  if (outcome === "saved") return action === "disable" ? "cleared" : "idle";
  if (outcome === "denied") return "denied";
  return action === "check" ? "check-failed" : "save-failed";
}
