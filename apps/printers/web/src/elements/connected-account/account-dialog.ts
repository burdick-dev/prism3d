import { html, nothing, type TemplateResult } from "lit";
import type { Accounts, Connection, Discovery, Job } from "../../settings/prusa-api";
import { statusLabels } from "./account-rows";
import { enrollment, type Review } from "./enrollment";
import { printerCount } from "./enrollment-review";

export type Panel = { mode: "manage" | "remove"; account: Connection } | { mode: "connect"; account?: Connection };

type DialogView = {
  accounts: Accounts;
  id: string;
  done: string;
  name: string;
  busy: Job["action"] | undefined;
  discovery: Discovery | undefined;
  review: Review | undefined;
  retryDiscovery: boolean;
  feedback: TemplateResult | typeof nothing;
  show(panel?: Panel): void;
  start(job: Job): void;
  setName(name: string): void;
  updateReview(review: Review): void;
};

function status(account?: Connection) {
  if (!account) return html`<span class="check-pending printers-connected-account-status">Not connected</span>`;
  const checked = new Date(account.checked_at);
  return html`<span class=${`printers-connected-account-status ${account.status === "connected" ? "check-passed" : "check-failed"}`}>${statusLabels[account.status]}</span>
    <time datetime=${checked.toISOString()}>Checked ${checked.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" })}</time>`;
}

function connectionNameUsed(accounts: Accounts, name: string, account?: Connection) {
  return accounts.connections.some(
    (other) => other.id !== account?.id && other.name.toLowerCase() === name.toLowerCase(),
  );
}

function connectionForm(view: DialogView, account?: Connection) {
  const name = view.name.trim();
  const busy = !!view.busy;
  const duplicate = connectionNameUsed(view.accounts, name, account);
  const disabled = busy || !name || duplicate;
  const submit = (e: Event) => {
    e.preventDefault();
    if (!disabled) view.start({ action: "connect", name, ...(account && { account }) });
  };
  const edit = (e: Event) => {
    if (e.currentTarget instanceof HTMLInputElement) view.setName(e.currentTarget.value);
  };
  return html`<form class="discover-settings-form printers-connected-account-form" @submit=${submit}>
    <label class="field printers-connected-account-field">Connection name<input .value=${view.name} placeholder="Home Prusa" autocomplete="off"
      required maxlength="60" ?disabled=${busy} @input=${edit}>
      ${duplicate ? html`<span class="hint">Choose a different name. You already use this one.</span>` : nothing}
    </label>
    <div class="discover-settings-actions printers-connected-account-actions">
      <button type="button" class="secondary" ?disabled=${busy} @click=${() => view.show(account && { mode: "manage", account })}>Cancel</button>
      <button type="submit" ?disabled=${disabled}>${busy ? "Opening Prusa…" : "Connect on Prusa’s site"}</button>
    </div>
  </form>`;
}

function connect(view: DialogView, account?: Connection) {
  return html`<dl class="provider-summary printers-connected-account-summary">
    <dt class="printers-connected-account-subject">Status</dt><dd class="printers-connected-account-detail">${status(account)}</dd>
    <dt class="printers-connected-account-subject">What it allows</dt><dd class="printers-connected-account-detail">
      Verify your Prusa account and look for printers in Prusa Connect. Nothing is added until you confirm.
    </dd>
  </dl>
  <p>This connection is private to your profile. You’ll sign in on Prusa’s site in this tab.
    Prism3D never asks for your password or codes. Your PrusaLink printers won’t change.</p>
  ${account ? html`<p>Your current connection stays in place until the new account is verified.</p>` : nothing}
  ${connectionForm(view, account)}`;
}

function removePanel(view: DialogView, account: Connection) {
  const busy = !!view.busy;
  return html`<p>Remove this connection from your profile and cancel any pending replacement? Your other connections
    and local printers won’t change. Revoke Prism3D’s access separately on Prusa’s site.</p>
  <div class="discover-settings-actions printers-connected-account-actions">
    <button type="button" class="secondary" ?disabled=${busy} @click=${() => view.show({ mode: "manage", account })}>Cancel</button>
    <button type="button" class="danger" ?disabled=${busy} @click=${() => view.start({ action: "disconnect", account })}>
      ${busy ? "Removing…" : "Remove"}
    </button>
  </div>`;
}

function discoverySummary(result: Discovery, view: DialogView) {
  const count = result.printers.length;
  return html`<p role="status"><strong>${count ? `${printerCount(count)} found` : "No printers found"}</strong>
    ${result.truncated ? " · Partial list. Prusa returned more results than Prism3D can show." : nothing}
  </p>
  <p>Nothing has been added. You can check for new printers later.</p>
  <div class="discover-settings-actions printers-connected-account-actions">
    ${
      count
        ? html`<button type="button" class="secondary"
      @click=${() => view.updateReview({ selected: new Set() })}>Review printers</button>`
        : nothing
    }
    <button type="button" class="secondary" @click=${() => view.show()}>Not now</button>
  </div>`;
}

function verificationActions(account: Connection, view: DialogView) {
  const connected = account.status === "connected";
  const retry = view.retryDiscovery || view.discovery?.printers.length === 0;
  const busy = !!view.busy;
  return html`${
    connected
      ? html`
    <button type="button" class="secondary" ?disabled=${busy} @click=${() => view.start({ action: "test", account })}>
      ${view.busy === "test" ? "Testing…" : "Test connection"}
    </button>
    <button type="button" class="secondary" ?disabled=${busy} @click=${() => view.start({ action: "printers", account })}>
      ${retry ? "Retry printer check" : "Check for new printers"}
    </button>
  `
      : nothing
  }
  <button type="button" class="secondary" ?disabled=${busy} @click=${() => view.show({ mode: "connect", account })}>
    ${connected ? "Use a different account" : "Reconnect"}
  </button>`;
}

function manage(view: DialogView, account: Connection) {
  const { accounts, discovery, review } = view;
  const busy = !!view.busy;
  if (discovery && review) {
    return enrollment({
      account,
      discovery,
      review,
      busy,
      done: view.done,
      start: view.start,
      cancel: () => view.show(),
      update: view.updateReview,
    });
  }
  return html`<p>Your connection to a Prusa account, private to your profile.</p>
    <dl class="provider-summary printers-connected-account-summary">
      <dt class="printers-connected-account-subject">Status</dt><dd class="printers-connected-account-detail">${status(account)}</dd>
      <dt class="printers-connected-account-subject">Provider</dt><dd class="printers-connected-account-detail">Prusa account</dd>
      <dt class="printers-connected-account-subject">Printables</dt>
      <dd class="printers-connected-account-detail">${account.printables_verified ? "Verified" : "Not verified · Printables actions stay off"}</dd>
      <dt class="printers-connected-account-subject">Prusa Connect</dt>
      <dd class="printers-connected-account-detail">${account.prusa_connect_verified ? "Verified" : "Printer access not tested"}</dd>
    </dl>
    ${discovery ? discoverySummary(discovery, view) : nothing}
    ${view.busy === "printers" ? html`<p role="status">Checking for printers…</p>` : nothing}
    <div class="discover-settings-actions printers-connected-account-actions">
      ${accounts.enabled ? verificationActions(account, view) : nothing}
      <button type="button" class="secondary" ?disabled=${busy} @click=${() => view.show()}>Close</button>
    </div>
    <button type="button" class="link" ?disabled=${busy} @click=${() => view.show({ mode: "remove", account })}>
      Remove connection
    </button>`;
}

export function accountDialog(panel: Panel, view: DialogView) {
  const title =
    panel.mode === "connect"
      ? "Prusa account"
      : panel.mode === "remove"
        ? `Remove ${panel.account.name}?`
        : panel.account.name;
  return html`<dialog class="dialog printers-settings-dialog provider-dialog printers-connected-account-dialog" aria-labelledby=${view.id}
    @cancel=${(e: Event) => {
      e.preventDefault();
      view.show();
    }}>
    <div class="dialog-body printers-connected-account-dialog-body">
      <h2 id=${view.id} class="printers-connected-account-dialog-title" tabindex="-1" data-modal-focus=${view.review ? nothing : panel.mode}>${title}</h2>
      ${
        panel.mode === "connect"
          ? connect(view, panel.account)
          : panel.mode === "remove"
            ? removePanel(view, panel.account)
            : manage(view, panel.account)
      }
      ${view.feedback}
    </div>
  </dialog>`;
}
