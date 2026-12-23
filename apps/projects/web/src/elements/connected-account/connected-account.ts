import { type BrowserRuntime, ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import {
  accountStatus,
  actionableAccount,
  actionFailure,
  callbackNotice,
  canManage,
  confirmed,
  type Feedback,
  type Operation,
} from "../../settings/community/account-status";
import {
  type AccountAction,
  type AccountError,
  type AccountOutcome,
  type AccountReading,
  changeCommunityAccount,
  communityAccount,
} from "../../settings/community/community-account-api";
import { AccountModal, type Draft } from "./dialog";
import { accountRows, type DialogAction } from "./rows";
import { eligibleIdentity, profileIdentity, signInLocation } from "./visit";
import "./connected-account.css";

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
  private activeRuntime: BrowserRuntime | undefined;
  private identity: string | undefined;
  private draft: Draft | undefined;
  private operation: Operation | undefined;
  private notice: Feedback | undefined;
  private receivedReturn = false;
  private focusReturn = false;
  private readonly modal = new AccountModal();

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    this.account.use(undefined, undefined);
    this.activeRuntime = undefined;
    this.resetDraft();
    super.disconnectedCallback();
  }

  protected override willUpdate() {
    this.captureReturn();
    const identity = eligibleIdentity(this.settings);
    if (this.identity !== undefined && identity !== this.identity) this.resetDraft();
    this.identity = identity;
    this.syncReader();
    this.confirmIfRead();
  }

  private captureReturn() {
    const { settings } = this;
    if (!settings || this.receivedReturn) return;
    this.receivedReturn = true;
    const outcomes = settings.returnUrl.searchParams.getAll("community");
    this.notice = callbackNotice(outcomes);
    this.focusReturn = outcomes.length > 0;
  }

  private syncReader() {
    const runtime = this.readRuntime();
    if (!runtime || !this.settings?.visible) this.modal.close(this);
    if (runtime !== this.activeRuntime) {
      this.activeRuntime = runtime;
      this.account.use(runtime, communityAccount);
    }
  }

  private readRuntime() {
    if (!this.identity) return undefined;
    if (!this.settings?.visible && !this.readWhileHidden) return undefined;
    return this.runtime ?? runtimeFor(this.ownerDocument);
  }

  protected override render() {
    if (!this.activeRuntime || !this.settings?.visible) return nothing;
    const status = this.status();
    const busy = Boolean(this.operation);
    const rows = accountRows(status, this.notice, this.operation?.action === "test", busy, {
      open: (action, event) => this.open(action, event),
      test: () => void this.submit("test"),
      retry: () => this.account.retry(),
    });
    const account = status.kind === "current" ? status.account : null;
    const dialog = this.modal.render(
      this.draft,
      account,
      busy,
      () => this.cancel(),
      (action) => void this.submit(action),
    );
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
    const operation = this.permittedOperation(action);
    if (!runtime || !operation) return;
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

  private permittedOperation(action: AccountAction): Operation | undefined {
    if (!this.settings?.visible || this.operation) return undefined;
    const account = actionableAccount(this.status(), action);
    if (!account || (action !== "test" && this.draft?.revision !== account.revision)) return undefined;
    return { action, account };
  }

  private handleOutcome(operation: Operation, outcome: AccountOutcome) {
    const url = outcome.kind === "authorization" ? outcome.takeUrl() : undefined;
    if (this.operation !== operation) return;
    if (outcome.kind === "authorization") this.redirect(url);
    else if (outcome.refreshAfter !== undefined) {
      operation.confirmation = outcome;
      this.requestUpdate();
    } else if (outcome.kind === "refused") this.refused(outcome.error);
  }

  private refused(error: AccountError) {
    this.notice = actionFailure(error);
    if (error.status === 401 && !this.settings?.ingressPath) this.redirect(signInLocation(this.ownerDocument.URL));
  }

  private redirect(url: string | undefined) {
    if (url && this.mayNavigate()) this.ownerDocument.location?.assign(url);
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
      !this.ownerDocument.hidden &&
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
}

export { ProjectsConnectedAccount as element };
