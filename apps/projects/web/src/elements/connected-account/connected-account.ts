import { type BrowserRuntime, ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import {
  accountStatus,
  actionableAccount,
  actionFailure,
  allows,
  callbackNotice,
  canManage,
  confirmed,
  type Feedback,
  type Operation,
} from "../../settings/community/account-status";
import {
  type AccountAction,
  type AccountOutcome,
  type AccountReading,
  changeCommunityAccount,
  communityAccount,
} from "../../settings/community/community-account-api";
import { AccountModal, accountDialog } from "./dialog";
import { accountRows, type DialogAction } from "./rows";
import { eligibleIdentity, profileIdentity, signInLocation } from "./visit";
import "./connected-account.css";

type Draft = { readonly action: DialogAction; readonly revision: string; readonly opener: HTMLElement };
let nextDialog = 0;

class ProjectsConnectedAccount extends LitElement {
  static override properties = {
    settings: { attribute: false },
    runtime: { attribute: false },
    readWhileHidden: { attribute: false },
  };

  declare settings: SectionContext | undefined;
  declare runtime: BrowserRuntime | undefined;
  /** Library requests just the readiness read; all account interaction stays in General. */
  declare readWhileHidden: boolean | undefined;
  private readonly account = new ResourceController<AccountReading>(this);
  private readonly dialogId = `projects-connected-account-dialog-${++nextDialog}`;
  private activeRuntime: BrowserRuntime | undefined;
  private identity: string | undefined;
  private visited = false;
  private foreground = true;
  private draft: Draft | undefined;
  private operation: Operation | undefined;
  private notice: Feedback | undefined;
  private receivedReturn = false;
  private focusReturn = false;
  private readonly modal = new AccountModal();

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    const doc = this.ownerDocument;
    this.foreground = !doc.hidden;
    doc.addEventListener("visibilitychange", this.onVisibility);
    doc.defaultView?.addEventListener("pagehide", this.onPageHide);
    doc.defaultView?.addEventListener("pageshow", this.onVisibility);
    doc.defaultView?.addEventListener("focus", this.onFocus);
  }

  override disconnectedCallback() {
    const doc = this.ownerDocument;
    doc.removeEventListener("visibilitychange", this.onVisibility);
    doc.defaultView?.removeEventListener("pagehide", this.onPageHide);
    doc.defaultView?.removeEventListener("pageshow", this.onVisibility);
    doc.defaultView?.removeEventListener("focus", this.onFocus);
    this.account.use(undefined, undefined);
    this.activeRuntime = undefined;
    this.resetDraft();
    super.disconnectedCallback();
  }

  protected override willUpdate() {
    const { settings } = this;
    if (settings && !this.receivedReturn) {
      this.receivedReturn = true;
      const outcomes = settings.returnUrl.searchParams.getAll("community");
      this.notice = callbackNotice(outcomes);
      this.focusReturn = outcomes.length > 0;
    }
    const identity = eligibleIdentity(settings);
    if (this.identity !== undefined && identity !== this.identity) this.resetDraft();
    this.identity = identity;
    const visible = Boolean(settings?.visible);
    const runtime =
      identity && this.foreground && (visible || this.readWhileHidden)
        ? (this.runtime ?? runtimeFor(this.ownerDocument))
        : undefined;
    if (runtime && visible) this.visited = true;
    else this.modal.close(this);
    if (runtime !== this.activeRuntime) {
      this.activeRuntime = runtime;
      this.account.use(runtime, communityAccount);
    }
    this.confirmIfRead();
  }

  protected override render() {
    if (!this.activeRuntime || !this.settings?.visible) return nothing;
    const status = this.status();
    const busy = Boolean(this.operation);
    const draft = this.draft;
    const rows = accountRows(status, this.notice, this.operation?.action === "test", busy, {
      open: (action, event) => this.open(action, event),
      test: () => void this.submit("test"),
      retry: () => this.account.retry(),
    });
    const account = status.kind === "current" ? status.account : null;
    const dialog =
      draft && account && draft.revision === account.revision && allows(draft.action, account)
        ? accountDialog(
            this.dialogId,
            draft.action,
            account,
            busy,
            () => this.cancel(),
            () => void this.submit(draft.action),
          )
        : nothing;
    return html`${rows}${dialog}`;
  }

  protected override updated() {
    if (!this.activeRuntime) return;
    const status = this.status();
    if (status.kind !== "loading") this.settings?.reportAvailable(canManage(status.account));
    if (!this.settings?.visible) return;
    if (this.focusReturn && status.kind !== "loading") {
      this.focusReturn = false;
      const title = this.querySelector<HTMLElement>(".projects-connected-account-title");
      title?.focus({ preventScroll: true });
      title?.scrollIntoView({ block: "center" });
    }
    if (this.modal.sync(this, this.draft?.opener)) this.draft = undefined;
  }

  private status() {
    if (this.account.value?.status === "signed-out") return accountStatus(this.account.value);
    const value = this.identity === profileIdentity(this.activeRuntime?.session) ? this.account.value : undefined;
    return accountStatus(value);
  }

  private open(action: DialogAction, event: Event) {
    const status = this.status();
    const opener = event.currentTarget;
    if (this.operation || status.kind !== "current" || !status.account || !(opener instanceof HTMLElement)) return;
    this.draft = { action, opener, revision: status.account.revision };
    this.requestUpdate();
  }

  private cancel() {
    this.modal.close(this, this.draft?.opener);
    this.draft = undefined;
    this.requestUpdate();
  }

  private async submit(action: AccountAction) {
    const runtime = this.activeRuntime;
    const account = actionableAccount(this.status(), action);
    if (!runtime || !this.settings?.visible || this.operation || !account) return;
    if (action !== "test" && this.draft?.revision !== account.revision) return;
    const operation: Operation = { action, account };
    this.operation = operation;
    this.notice = undefined;
    this.requestUpdate();
    try {
      const outcome = await runtime.mutate(changeCommunityAccount, operation);
      this.handleOutcome(operation, outcome);
    } catch (error) {
      if (this.operation === operation) this.notice = actionFailure(error);
    } finally {
      if (this.operation === operation && !operation.confirmation) this.complete();
    }
  }

  private handleOutcome(operation: Operation, outcome: AccountOutcome) {
    if (outcome.kind === "authorization") {
      const url = outcome.takeUrl();
      if (url && this.operation === operation && this.mayNavigate())
        this.ownerDocument.defaultView?.location.assign(url);
    } else if (this.operation !== operation) return;
    else if (outcome.refreshAfter !== undefined) {
      operation.confirmation = outcome;
      this.requestUpdate();
    } else if (outcome.kind === "refused") {
      this.notice = actionFailure(outcome.error);
      if (outcome.error.status === 401 && this.mayNavigate() && !this.settings?.ingressPath) {
        this.ownerDocument.location?.assign(signInLocation(this.ownerDocument.URL));
      }
    }
  }

  private confirmIfRead() {
    const result = confirmed(this.operation, this.account.value);
    if (result) {
      this.notice = result.notice;
      this.complete();
    }
  }

  private complete() {
    this.operation = undefined;
    this.cancel();
  }

  private mayNavigate() {
    return (
      this.isConnected &&
      this.settings?.visible &&
      this.foreground &&
      this.identity === profileIdentity(this.activeRuntime?.session)
    );
  }

  private resetDraft() {
    this.modal.close(this);
    this.draft = undefined;
    this.operation = undefined;
    this.notice = undefined;
    this.focusReturn = false;
  }

  private onPageHide = () => {
    this.foreground = false;
    if (this.visited) this.resetDraft();
    this.requestUpdate();
  };

  private onVisibility = () => {
    if (this.ownerDocument.hidden) return this.onPageHide();
    this.foreground = true;
    this.requestUpdate();
  };

  private onFocus = () => {
    if (!this.visited || !this.settings?.visible || this.focusReturn) return;
    this.resetDraft();
    if (this.activeRuntime) this.account.use(this.activeRuntime, communityAccount);
    this.requestUpdate();
  };
}

export { ProjectsConnectedAccount as element };
