import { type Resource, ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type PropertyValues } from "lit";
import {
  type Accounts,
  type Discovery,
  type Job,
  PrusaError,
  PrusaReadbackError,
  prusaAccounts,
  prusaAction,
  type Result,
} from "../../settings/prusa-api";
import { failure, type Problem, prusaReturn, stale } from "../../settings/prusa-notices";
import { SettingsElement, SettingsModal } from "../../settings/view";
import { accountDialog, type Panel } from "./account-dialog";
import { accountFeedback, accountRows, type Unavailable, unavailableAccounts } from "./account-rows";
import type { Review } from "./enrollment";
import "./connected-account.css";

type Visit = { abort: AbortController; resource: Resource<Accounts> };

class PrintersConnectedAccount extends SettingsElement {
  private readonly accounts = new ResourceController<Accounts>(this);
  private readonly modal = new SettingsModal(this);
  // Undefined before capture, null after the one-shot return has been handled.
  private callback: ReturnType<typeof prusaReturn> | null | undefined;
  private visit: Visit | undefined;
  private panel: Panel | undefined;
  private busy: Job["action"] | undefined;
  private error: Problem | undefined;
  private notice: string | undefined;
  private discovery: Discovery | undefined;
  private review: Review | undefined;
  private retryDiscovery = false;
  private name = "";
  private unavailable: Unavailable;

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
    this.discovery = this.review = undefined;
    this.busy = undefined;
    this.error = this.notice = undefined;
    this.retryDiscovery = false;
    this.unavailable = undefined;
    this.name = "";
  }

  private get visible() {
    return !!this.settings?.visible && !this.ownerDocument.hidden;
  }

  protected override willUpdate(changed: PropertyValues<this>) {
    if (changed.has("settings") && this.sessionChanged(changed.get("settings"))) this.resetVisit();
    if (this.callback === undefined && this.settings) {
      this.callback = prusaReturn(this.settings.returnUrl);
    }
    if (!this.visit && this.visible) {
      this.visit = { abort: new AbortController(), resource: prusaAccounts() };
      this.accounts.use(this.runtime, this.visit.resource);
    }
  }

  protected override updated() {
    const value = this.accounts.value;
    if (!this.visible || !this.callback || value?.status !== "ready") return;
    const { id, error } = this.callback;
    this.callback = null;
    this.error = error;
    if (!id || !value.data.enabled) {
      if (error) this.requestUpdate();
      return;
    }
    const account = value.data.connections.find((item) => item.id === id && item.status === "connected");
    if (account) {
      this.show({ mode: "manage", account });
      void this.run({ action: "printers", account });
    } else {
      this.error = stale;
      this.requestUpdate();
    }
  }

  private show = (panel?: Panel, opener?: EventTarget | null) => {
    if (this.busy) return;
    if (opener) this.modal.remember(opener);
    this.panel = panel;
    this.name = panel?.account?.name ?? "";
    this.discovery = this.review = this.error = this.notice = undefined;
    this.retryDiscovery = false;
    this.requestUpdate();
  };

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
      this.unavailable = "guest";
    } else if (error instanceof PrusaReadbackError) {
      this.show();
      this.unavailable = "load-failed";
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

  private run = async (job: Job) => {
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
  };

  protected override render() {
    if (!this.settings || (!this.visible && !this.visit)) return nothing;
    const value = this.accounts.value;
    if (value?.status !== "ready" || this.unavailable)
      return unavailableAccounts(value, this.unavailable, this.settings.ingressPath, this.ownerDocument, this.refresh);
    const rows = accountRows(value.data, this.show);
    const feedback = accountFeedback(this.error, this.notice);
    const dialog =
      this.panel &&
      accountDialog(this.panel, {
        accounts: value.data,
        id: `${this.uid}-prusa`,
        done: this.href("/"),
        name: this.name,
        busy: this.busy,
        discovery: this.discovery,
        review: this.review,
        retryDiscovery: this.retryDiscovery,
        feedback,
        show: this.show,
        start: (job) => void this.run(job),
        setName: (name) => {
          this.name = name;
          this.requestUpdate();
        },
        updateReview: (review) => {
          this.review = review;
          this.requestUpdate();
        },
      });
    return html`${this.panel ? nothing : feedback}${rows}${dialog ?? nothing}`;
  }
}

export { PrintersConnectedAccount as element };
