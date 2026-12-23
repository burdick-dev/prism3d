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
import {
  advertisedConnection,
  failure,
  type Problem,
  prusaReturn,
  selectionFailure,
  stale,
} from "../../settings/prusa-notices";
import { SettingsElement, SettingsModal } from "../../settings/view";
import { accountDialog, type Panel } from "./account-dialog";
import { accountFeedback, accountRows, type Unavailable, unavailableAccounts } from "./account-rows";
import type { Review } from "./enrollment";
import { mergeChecks } from "./enrollment-outcomes";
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
    const account = advertisedConnection(value.data, id);
    if (account) {
      this.show({ mode: "manage", account });
      void this.run({ action: "printers", account });
    } else {
      this.error = id && value.data.enabled ? stale : error;
      if (this.error) this.requestUpdate();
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

  private complete(job: Job, result: Result | undefined) {
    if (!result) return;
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
    if (job.action === "disconnect" && !accounts.connections.some(({ id }) => id === job.account.id)) {
      this.show();
      this.notice = "Prusa connection removed from your profile.";
      return;
    }
    const account = advertisedConnection(accounts, job.account?.id, job.account?.revision);
    if (!account || job.action === "disconnect") {
      this.show();
      this.error = stale;
      return;
    }
    this.panel = { mode: "manage", account };
    if (result.discovery) this.discovery = result.discovery;
    this.review = mergeChecks(this.review, result.checks);
    if (job.action === "test") this.notice = "Connection test passed.";
  }

  private conflict(job: Job, result: Result) {
    this.show();
    if (job.action !== "test-printers" && job.action !== "enroll") {
      this.error = failure(result.conflict);
      return;
    }
    const account = advertisedConnection(result.accounts, job.account.id, job.account.revision);
    if (account) {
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
    } else {
      const selection = selectionFailure(job, reason);
      this.error = selection ?? failure(error);
      if (!selection) this.retryDiscovery = job.action === "printers";
    }
  }

  private start(job: Job) {
    this.busy = job.action;
    this.notice = this.error = undefined;
    if (job.action === "test" || job.action === "printers") this.discovery = this.review = undefined;
    this.requestUpdate();
  }

  private run = async (job: Job) => {
    const visit = this.visit;
    if (!visit || this.busy || !this.visible) return;
    this.start(job);
    try {
      let reply: Result | undefined;
      const action = prusaAction(visit.resource, job, visit.abort.signal, (result) => {
        reply = result;
      });
      await this.runtime.mutate(action, undefined);
      if (visit !== this.visit) return;
      this.busy = undefined;
      this.complete(job, reply);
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
