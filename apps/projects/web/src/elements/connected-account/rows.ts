import { html, nothing } from "lit";
import { type AccountStatus, allows, canManage, type Feedback } from "../../settings/community/account-status";
import type { AccountAction, CommunityAccount } from "../../settings/community/community-account-api";

const statusLabels = {
  connected: "Connected",
  expired: "Sign-in expired",
  not_connected: "Not connected",
};

type RowActions = {
  readonly open: (action: "connect" | "disconnect", event: Event) => void;
  readonly test: () => void;
  readonly retry: () => void;
};

export function accountRows(
  status: AccountStatus,
  notice: Feedback | undefined,
  checking: boolean,
  busy: boolean,
  actions: RowActions,
) {
  return html`
    <fieldset class="projects-connected-account-row projects-connected-account-verification" aria-label="MyMiniFactory">
      <div>
        <strong class="projects-connected-account-title" tabindex="-1">MyMiniFactory</strong>
        ${accountSummary(status, checking)}
      </div>
      ${rowControls(status, busy, actions)}
      ${status.kind === "current" ? result(notice) : nothing}
    </fieldset>
    ${unavailable("Thingiverse")}
    ${unavailable("Bambu Cloud (MakerWorld)")}
    ${unavailable("Snapmaker Space", "Use your Snapmaker account on the site.")}
  `;
}

function unavailable(name: string, note?: string) {
  return html`<div class="projects-connected-account-row">
    <div>
      <strong class="projects-connected-account-name">${name}</strong>
      <p class="projects-connected-account-copy">Not available yet${note ? ` · ${note}` : ""}</p>
    </div>
  </div>`;
}

function accountSummary(status: AccountStatus, checking: boolean) {
  if (status.kind === "loading")
    return html`<p class="projects-connected-account-copy" role="status">Loading connection…</p>`;
  const { account } = status;
  if (account === null) {
    return status.kind === "failed" ? nothing : html`<p class="projects-connected-account-copy">Not available yet</p>`;
  }
  return knownAccount(account, status.kind === "current" && checking);
}

function knownAccount(account: CommunityAccount, checking: boolean) {
  if (!canManage(account)) {
    return html`<p class="projects-connected-account-copy">
      Setup required on the workshop server.
      <a
        class="projects-connected-account-guide"
        href="https://github.com/burdick-dev/prism3d/blob/main/docs/guides/discover.md#enable-myminifactory-as-an-operator"
        target="_blank"
        rel="noreferrer"
      >Open the setup guide</a>
    </p>`;
  }
  return html`
    <p class="projects-connected-account-copy" role="status">${checking ? "Checking…" : savedStatus(account)}</p>
    <p class="projects-connected-account-copy">${account.enabled ? "Account verification only" : "Account verification is disabled."}</p>
  `;
}

export function savedStatus({ status, checked_at }: CommunityAccount, summary = false) {
  const checked = checked_at === null ? null : new Date(checked_at * 1000);
  return html`<span class=${summary ? "projects-connected-account-summary-state" : ""} data-state=${status}>${statusLabels[status]}</span>${
    checked
      ? html`<time class="projects-connected-account-time" datetime=${checked.toISOString()}>Checked ${checked.toLocaleString(
          undefined,
          { dateStyle: "medium", timeStyle: "short" },
        )}</time>`
      : nothing
  }`;
}

function rowControls(status: AccountStatus, busy: boolean, actions: RowActions) {
  if (status.kind === "failed") return loadError(status, actions.retry);
  if (status.kind !== "current" || !canManage(status.account)) return nothing;
  const { account } = status;
  return html`<div class="projects-connected-account-actions">
    ${allows("test", account) ? actionButton("Test connection", "secondary", busy, actions.test) : nothing}
    ${
      allows("connect", account)
        ? actionButton(account.status === "not_connected" ? "Connect" : "Reconnect", "secondary", busy, (event) =>
            actions.open("connect", event),
          )
        : nothing
    }
    ${
      allows("disconnect", account)
        ? actionButton("Disconnect", "link", busy, (event) => actions.open("disconnect", event))
        : nothing
    }
  </div>`;
}

export function actionButton(
  label: string,
  variant: "primary" | "secondary" | "link" | "danger",
  disabled: boolean,
  action: (event: Event) => void,
) {
  return html`<button type="button" class="projects-connected-account-button" data-variant=${variant} ?disabled=${disabled} @click=${action}>${label}</button>`;
}

function result(notice: Feedback | undefined) {
  if (!notice) return nothing;
  if (notice.kind === "error") return alert(notice.code, notice.message);
  return html`<p class="projects-connected-account-copy projects-connected-account-feedback" role="status">${notice.message}</p>`;
}

function loadError({ account, problem }: Extract<AccountStatus, { kind: "failed" }>, retry: () => void) {
  const { code, message } = problem;
  const warning = account ? " The last status may be out of date." : "";
  return html`
    ${alert(account ? `outdated_${code}` : code, message + warning)}
    ${problem.retry ? actionButton("Retry account status", "secondary", false, retry) : nothing}
  `;
}

function alert(code: string, message: string) {
  return html`<p class="projects-connected-account-alert projects-connected-account-feedback" role="alert" data-error=${code}>${message}</p>`;
}

export type DialogAction = Exclude<AccountAction, "test">;
