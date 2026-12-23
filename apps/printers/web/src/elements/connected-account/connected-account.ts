import { type Resource, ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type PropertyValues } from "lit";
import {
  type Accounts,
  type Connection,
  type Discovery,
  type Job,
  PrusaError,
  PrusaReadbackError,
  prusaAccounts,
  prusaAction,
  type Result,
} from "../../settings/prusa-api";
import { failure, type Problem, prusaReturn, stale } from "../../settings/prusa-notices";
import { banner, SettingsElement, SettingsModal } from "../../settings/view";
import { enrollment, printerCount, type Review } from "./enrollment";
import "./connected-account.css";

type Panel = { mode: "manage" | "remove"; account: Connection } | { mode: "connect"; account?: Connection };
type Visit = { abort: AbortController; resource: Resource<Accounts> };
const statusLabels = { connected: "Connected", expired: "Sign-in expired", unavailable: "Unavailable" };

class PrintersConnectedAccount extends SettingsElement {
  private readonly accounts = new ResourceController<Accounts>(this);
  private readonly modal = new SettingsModal(this);
  private callback: ReturnType<typeof prusaReturn> | undefined;
  private capturedReturn = false;
  private visit: Visit | undefined;
  private panel: Panel | undefined;
  private busy: Job["action"] | undefined;
  private error: Problem | undefined;
  private notice: string | undefined;
  private discovery: Discovery | undefined;
  private review: Review | undefined;
  private retryDiscovery = false;
  private name = "";
  private guest = false;
  private loadFailed = false;

  private refresh = () => {
    this.resetVisit();
    this.requestUpdate();
  };

  override disconnectedCallback() {
    this.resetVisit();
    super.disconnectedCallback();
  }

  private resetVisit() {
    this.visit?.abort.abort();
    this.visit = undefined;
    this.accounts.use(undefined, undefined);
    this.panel = undefined;
    this.discovery = undefined;
    this.review = undefined;
    this.busy = undefined;
    this.error = undefined;
    this.notice = undefined;
    this.retryDiscovery = this.loadFailed = this.guest = false;
    this.name = "";
  }

  private get visible() {
    return !!this.settings?.visible && !this.ownerDocument.hidden;
  }

  protected override willUpdate(changed: PropertyValues<this>) {
    if (changed.has("settings") && this.sessionChanged(changed.get("settings"))) this.resetVisit();
    if (!this.capturedReturn && this.settings) {
      this.capturedReturn = true;
      this.callback = prusaReturn(this.settings.returnUrl);
    }
    if (!this.visit && this.visible) {
      this.visit = { abort: new AbortController(), resource: prusaAccounts() };
      this.accounts.use(this.runtime, this.visit.resource);
    }
  }

  protected override updated() {
    const value = this.accounts.value;
    if (this.visible && this.callback && value?.status === "ready") {
      const { id, error } = this.callback;
      this.callback = undefined;
      this.error = error;
      if (value.data.enabled && id) {
        const account = value.data.connections.find((item) => item.id === id && item.status === "connected");
        if (account) {
          this.show({ mode: "manage", account });
          void this.run({ action: "printers", account });
          return;
        }
        this.error = stale;
      }
      if (this.error) this.requestUpdate();
    }
  }

  private show(panel?: Panel, opener?: EventTarget | null) {
    if (this.busy) return;
    if (opener) this.modal.remember(opener);
    this.panel = panel;
    this.name = panel?.account?.name ?? "";
    this.discovery = this.review = this.error = this.notice = undefined;
    this.retryDiscovery = false;
    this.requestUpdate();
  }

  private latest(accounts: Accounts, job: Job) {
    return accounts.connections.find(({ id }) => id === job.account?.id);
  }

  private complete(job: Job, result: Result) {
    if (result.url) {
      this.show();
      // Outside the shell's same-origin navigation. The request validates the literal provider endpoint.
      this.ownerDocument.defaultView?.location.assign(result.url);
      return;
    }
    if (result.conflict) {
      this.conflict(job, result);
      return;
    }
    if (job.action === "enroll" && this.review) {
      this.review = { ...this.review, added: true };
      return;
    }
    if (!result.accounts) return;
    this.admit(job, result, result.accounts);
  }

  private admit(job: Job, result: Result, accounts: Accounts) {
    const account = this.latest(accounts, job);
    if (job.action === "disconnect" && !account) {
      this.show();
      this.notice = "Prusa connection removed from your profile.";
    } else if (
      !accounts.enabled ||
      account?.revision !== job.account?.revision ||
      account?.status !== "connected" ||
      job.action === "disconnect"
    ) {
      this.show();
      this.error = stale;
    } else {
      this.panel = { mode: "manage", account };
      if (result.discovery) this.discovery = result.discovery;
      if (result.checks && this.review) {
        this.review = { ...this.review, checks: new Map([...(this.review.checks ?? []), ...result.checks]) };
      }
      if (job.action === "test") this.notice = "Connection test passed.";
    }
  }

  private conflict(job: Job, result: Result) {
    const accounts = result.accounts;
    const account = accounts && this.latest(accounts, job);
    this.show();
    if (job.action !== "test-printers" && job.action !== "enroll") {
      this.error = failure(result.conflict);
      return;
    }
    if (accounts?.enabled && account?.revision === job.account.revision && account.status === "connected") {
      this.panel = { mode: "manage", account };
      this.error = {
        code: "printers_changed",
        message: "Printer access or availability changed. Check for printers again before adding them.",
      };
      this.retryDiscovery = true;
    } else {
      this.error = stale;
    }
  }

  private fail(job: Job, error: unknown) {
    const reason = error instanceof PrusaReadbackError ? error.failure : error;
    if (reason instanceof PrusaError && reason.status === 401) {
      this.show();
      this.guest = true;
    } else if (error instanceof PrusaReadbackError) {
      this.show();
      this.loadFailed = true;
    } else if (
      (job.action === "test-printers" || job.action === "enroll") &&
      reason instanceof PrusaError &&
      reason.status === 422
    ) {
      this.error = { code: "selection", message: "Check your printer selection, names and locations." };
    } else {
      this.error = failure(error);
      this.retryDiscovery = job.action === "printers";
    }
  }

  private async run(job: Job) {
    const visit = this.visit;
    if (!visit || this.busy || !this.visible) return;
    this.busy = job.action;
    this.notice = this.error = undefined;
    if (job.action === "test" || job.action === "printers") this.discovery = this.review = undefined;
    this.requestUpdate();
    try {
      let reply: Result | undefined;
      const action = prusaAction(visit.resource, job, visit.abort.signal, (result) => {
        reply = result;
      });
      await this.runtime.mutate(action, undefined);
      if (visit !== this.visit) return;
      this.busy = undefined;
      if (reply) this.complete(job, reply);
    } catch (error) {
      if (visit !== this.visit) return;
      this.busy = undefined;
      this.fail(job, error);
    }
    this.requestUpdate();
  }

  private feedback() {
    if (this.error) return banner(this.error.message, this.error.code);
    return this.notice ? html`<p role="status">${this.notice}</p>` : nothing;
  }

  private signInFirst() {
    return html`<fieldset class="connection-row community-account printers-connected-account-row" aria-label="Prusa Connect">
      <div><strong>Prusa Connect</strong>
        <p>Sign in to Prism3D first. A connected account belongs to one profile, even in an open workshop.</p>
        <p>Local printers, public search and manual imports still work without signing in.</p>
      </div>
      ${
        this.settings?.ingressPath
          ? nothing
          : html`<button type="button" class="secondary"
        @click=${() => this.ownerDocument.defaultView?.location.assign("/login?next=%2Fsettings%3Fcategory%3Dgeneral%23connected-accounts")}>
        Sign in to Prism3D</button>`
      }
    </fieldset>`;
  }

  private rows(accounts: Accounts) {
    const another = accounts.connections.length > 0;
    const name = another && accounts.enabled ? "Another Prusa account" : "Prusa Connect";
    return html`${accounts.connections.map(
      (account) => html`
      <fieldset class="connection-row printers-connected-account-row" aria-label=${account.name}>
        <div><strong>${account.name}</strong><p>Prusa Connect · ${statusLabels[account.status]}</p></div>
        <button type="button" class="secondary" @click=${(e: Event) => this.show({ mode: "manage", account }, e.currentTarget)}>
          Manage
        </button>
      </fieldset>
    `,
    )}
    <fieldset class="connection-row printers-connected-account-row" aria-label=${name}>
      <div><strong tabindex="-1" data-modal-opener>${name}</strong>
        <p>${accounts.unavailable ?? (another ? "Add a different Prusa account under its own name" : "Not connected")}</p>
      </div>
      ${
        accounts.enabled
          ? html`<button type="button" class="secondary"
        @click=${(e: Event) => this.show({ mode: "connect" }, e.currentTarget)}>Connect</button>`
          : nothing
      }
    </fieldset>`;
  }

  private status(account?: Connection) {
    if (!account) return html`<span class="check-pending printers-connected-account-status">Not connected</span>`;
    const checked = new Date(account.checked_at);
    return html`<span class=${`printers-connected-account-status ${account.status === "connected" ? "check-passed" : "check-failed"}`}>${statusLabels[account.status]}</span>
      <time datetime=${checked.toISOString()}>Checked ${checked.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}</time>`;
  }

  private connect(accounts: Accounts, account?: Connection) {
    const name = this.name.trim();
    const busy = !!this.busy;
    const duplicate = accounts.connections.some(
      (other) => other.id !== account?.id && other.name.toLowerCase() === name.toLowerCase(),
    );
    return html`<dl class="provider-summary printers-connected-account-summary">
      <dt class="printers-connected-account-subject">Status</dt><dd class="printers-connected-account-detail">${this.status(account)}</dd>
      <dt class="printers-connected-account-subject">What it allows</dt><dd class="printers-connected-account-detail">
        Verify your Prusa account and look for printers in Prusa Connect. Nothing is added until you confirm.
      </dd>
    </dl>
    <p>This connection is private to your profile. You’ll sign in on Prusa’s site in this tab.
      Prism3D never asks for your password or codes. Your PrusaLink printers won’t change.</p>
    ${account ? html`<p>Your current connection stays in place until the new account is verified.</p>` : nothing}
    <form class="discover-settings-form printers-connected-account-form" @submit=${(e: Event) => {
      e.preventDefault();
      if (name && !duplicate && !busy) void this.run({ action: "connect", name, ...(account && { account }) });
    }}>
      <label class="field printers-connected-account-field">Connection name<input .value=${this.name} placeholder="Home Prusa" autocomplete="off"
        required maxlength="60" ?disabled=${busy} @input=${(e: Event) => {
          this.name = (e.currentTarget as HTMLInputElement).value;
          this.requestUpdate();
        }}>
        ${duplicate ? html`<span class="hint">Choose a different name. You already use this one.</span>` : nothing}
      </label>
      <div class="discover-settings-actions printers-connected-account-actions">
        <button type="button" class="secondary" ?disabled=${busy} @click=${() => this.show(account && { mode: "manage", account })}>Cancel</button>
        <button type="submit" ?disabled=${busy || !name || duplicate}>${busy ? "Opening Prusa…" : "Connect on Prusa’s site"}</button>
      </div>
    </form>`;
  }

  private removePanel(account: Connection) {
    const busy = !!this.busy;
    return html`<p>Remove this connection from your profile and cancel any pending replacement? Your other connections
      and local printers won’t change. Revoke Prism3D’s access separately on Prusa’s site.</p>
    <div class="discover-settings-actions printers-connected-account-actions">
      <button type="button" class="secondary" ?disabled=${busy} @click=${() => this.show({ mode: "manage", account })}>Cancel</button>
      <button type="button" class="danger" ?disabled=${busy} @click=${() => this.run({ action: "disconnect", account })}>
        ${busy ? "Removing…" : "Remove"}
      </button>
    </div>`;
  }

  private discoverySummary(result: Discovery) {
    const count = result.printers.length;
    return html`<p role="status"><strong>${count ? `${printerCount(count)} found` : "No printers found"}</strong>
      ${result.truncated ? " · Partial list. Prusa returned more results than Prism3D can show." : nothing}
    </p>
    <p>Nothing has been added. You can check for new printers later.</p>
    <div class="discover-settings-actions printers-connected-account-actions">
      ${
        count
          ? html`<button type="button" class="secondary" @click=${() => {
              this.review = { selected: new Set() };
              this.requestUpdate();
            }}>Review printers</button>`
          : nothing
      }
      <button type="button" class="secondary" @click=${() => this.show()}>Not now</button>
    </div>`;
  }

  private manage(accounts: Accounts, account: Connection) {
    const busy = !!this.busy;
    if (this.discovery && this.review) {
      return enrollment({
        account,
        discovery: this.discovery,
        review: this.review,
        busy,
        done: this.href("/"),
        start: (job) => void this.run(job),
        cancel: () => this.show(),
        update: (review) => {
          this.review = review;
          this.requestUpdate();
        },
      });
    }
    return html`<p>Your connection to a Prusa account, private to your profile.</p>
      <dl class="provider-summary printers-connected-account-summary">
        <dt class="printers-connected-account-subject">Status</dt><dd class="printers-connected-account-detail">${this.status(account)}</dd>
        <dt class="printers-connected-account-subject">Provider</dt><dd class="printers-connected-account-detail">Prusa account</dd>
        <dt class="printers-connected-account-subject">Printables</dt>
        <dd class="printers-connected-account-detail">${account.printables_verified ? "Verified" : "Not verified · Printables actions stay off"}</dd>
        <dt class="printers-connected-account-subject">Prusa Connect</dt>
        <dd class="printers-connected-account-detail">${account.prusa_connect_verified ? "Verified" : "Printer access not tested"}</dd>
      </dl>
      ${this.discovery ? this.discoverySummary(this.discovery) : nothing}
      ${this.busy === "printers" ? html`<p role="status">Checking for printers…</p>` : nothing}
      <div class="discover-settings-actions printers-connected-account-actions">
        ${accounts.enabled ? this.verificationActions(account, busy) : nothing}
        <button type="button" class="secondary" ?disabled=${busy} @click=${() => this.show()}>Close</button>
      </div>
      <button type="button" class="link" ?disabled=${busy} @click=${() => this.show({ mode: "remove", account })}>
        Remove connection
      </button>`;
  }

  private verificationActions(account: Connection, busy: boolean) {
    const connected = account.status === "connected";
    const retry = this.retryDiscovery || this.discovery?.printers.length === 0;
    return html`${
      connected
        ? html`
      <button type="button" class="secondary" ?disabled=${busy} @click=${() => this.run({ action: "test", account })}>
        ${this.busy === "test" ? "Testing…" : "Test connection"}
      </button>
      <button type="button" class="secondary" ?disabled=${busy} @click=${() => this.run({ action: "printers", account })}>
        ${retry ? "Retry printer check" : "Check for new printers"}
      </button>
    `
        : nothing
    }
    <button type="button" class="secondary" ?disabled=${busy} @click=${() => this.show({ mode: "connect", account })}>
      ${connected ? "Use a different account" : "Reconnect"}
    </button>`;
  }

  private dialog(panel: Panel, accounts: Accounts) {
    const title =
      panel.mode === "connect"
        ? "Prusa account"
        : panel.mode === "remove"
          ? `Remove ${panel.account.name}?`
          : panel.account.name;
    const id = `${this.uid}-prusa`;
    return html`<dialog class="dialog printers-settings-dialog provider-dialog printers-connected-account-dialog" aria-labelledby=${id}
      @cancel=${(e: Event) => {
        e.preventDefault();
        this.show();
      }}>
      <div class="dialog-body printers-connected-account-dialog-body">
        <h2 id=${id} class="printers-connected-account-dialog-title" tabindex="-1" data-modal-focus=${this.review ? nothing : panel.mode}>${title}</h2>
        ${
          panel.mode === "connect"
            ? this.connect(accounts, panel.account)
            : panel.mode === "remove"
              ? this.removePanel(panel.account)
              : this.manage(accounts, panel.account)
        }
        ${this.feedback()}
      </div>
    </dialog>`;
  }

  protected override render() {
    if (!this.settings || (!this.visible && !this.visit)) return nothing;
    const value = this.accounts.value;
    if (
      this.guest ||
      value?.status === "signed-out" ||
      (value?.status === "failed" && value.error instanceof PrusaError && value.error.status === 401)
    ) {
      return this.signInFirst();
    }
    if (this.loadFailed || value?.status === "failed") {
      return html`<div class="connection-row printers-connected-account-row">${banner("Could not load your Prusa connections. Try again.", "load_failed")}
        <button type="button" class="secondary" @click=${this.refresh}>Retry</button></div>`;
    }
    if (value?.status !== "ready") return html`<p role="status">Loading Prusa accounts…</p>`;
    const { data } = value;
    return html`${this.panel ? nothing : this.feedback()}${this.rows(data)}${this.panel ? this.dialog(this.panel, data) : nothing}`;
  }
}

export { PrintersConnectedAccount as element };
