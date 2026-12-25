import { html, nothing } from "lit";
import { allows, revocation } from "../../settings/community/account-status";
import type { CommunityAccount } from "../../settings/community/community-account-api";
import { actionButton, type DialogAction, savedStatus } from "./rows";

const dialogs = {
  disconnect: { heading: "Disconnect MyMiniFactory?", progress: "Disconnecting…", confirm: "Disconnect" },
  connect: {
    heading: "MyMiniFactory",
    progress: "Waiting for MyMiniFactory sign-in…",
    confirm: "Continue on MyMiniFactory",
  },
};

export type Draft = { readonly action: DialogAction; readonly revision: string; readonly opener: HTMLElement };

let nextDialog = 0;

export class AccountModal {
  private readonly id = `projects-connected-account-dialog-${++nextDialog}`;
  private dialog: HTMLDialogElement | undefined;

  render(
    draft: Draft | undefined,
    account: CommunityAccount | null,
    busy: boolean,
    cancel: () => void,
    submit: (action: DialogAction) => void,
  ) {
    if (!draft || !account || draft.revision !== account.revision || !allows(draft.action, account)) return nothing;
    return accountDialog(this.id, draft.action, account, busy, cancel, () => submit(draft.action));
  }

  /** Reports when an open dialog disappeared because the draft no longer matches the saved status. */
  sync(host: HTMLElement, opener: HTMLElement | undefined) {
    const dialog = host.querySelector<HTMLDialogElement>(".projects-connected-account-dialog");
    if (dialog && dialog !== this.dialog) {
      this.dialog = dialog;
      dialog.showModal();
      dialog.querySelector<HTMLElement>(".projects-connected-account-dialog-title")?.focus();
    } else if (!dialog && this.dialog) {
      this.close(host, opener);
      return true;
    }
    return false;
  }

  close(host: HTMLElement, opener?: HTMLElement) {
    this.dialog?.close();
    this.dialog = undefined;
    if (!opener) return;
    if (opener.isConnected) opener.focus();
    if (host.ownerDocument.activeElement !== opener) {
      host.querySelector<HTMLElement>(".projects-connected-account-title")?.focus();
    }
  }
}

function accountDialog(
  id: string,
  action: DialogAction,
  account: CommunityAccount,
  busy: boolean,
  cancel: () => void,
  confirm: () => void,
) {
  const { heading, progress, confirm: label } = dialogs[action];
  const removing = action === "disconnect";
  return html`<dialog class="projects-connected-account-dialog" aria-labelledby=${id} @cancel=${(event: Event) => {
    event.preventDefault();
    if (!busy) cancel();
  }}>
    <div class="projects-connected-account-dialog-body">
      <h2 class="projects-connected-account-dialog-title" id=${id} tabindex="-1">${heading}</h2>
      ${removing ? disconnectDetails() : consent(account)}
      ${busy ? html`<p class="projects-connected-account-dialog-copy" role="status">${progress}</p>` : nothing}
      <div class="projects-connected-account-actions">
        ${actionButton("Cancel", "secondary", busy, cancel)}
        ${actionButton(label, removing ? "danger" : "primary", busy, confirm)}
      </div>
    </div>
  </dialog>`;
}

function consent(account: CommunityAccount) {
  return html`
    <dl class="projects-connected-account-summary">
      <dt class="projects-connected-account-summary-label">Status</dt>
      <dd class="projects-connected-account-summary-value">${savedStatus(account, true)}</dd>
      <dt class="projects-connected-account-summary-label">What Prism3D uses</dt>
      <dd class="projects-connected-account-summary-value">Account verification only</dd>
    </dl>
    <p class="projects-connected-account-dialog-copy">MyMiniFactory’s basic permission can let an app read private data and act on your behalf.</p>
    <p class="projects-connected-account-dialog-copy">
      This connection doesn’t enable downloads, imports or printer access. Prism3D doesn’t keep MyMiniFactory profile data.
    </p>
    <p class="projects-connected-account-dialog-copy">Sign in on MyMiniFactory in this tab. MyMiniFactory handles all verification steps, including MFA.</p>
    ${
      account.status === "connected"
        ? html`<p class="projects-connected-account-dialog-copy">Your current connection stays in place until the new one is verified.</p>`
        : nothing
    }
  `;
}

function disconnectDetails() {
  return html`
    <p class="projects-connected-account-dialog-copy" role="note" data-consequence="local-disconnect">
      This removes the connection only from your Prism3D profile and stops account verification. ${revocation}
    </p>
    <p class="projects-connected-account-dialog-copy">Search providers, communities, imported projects and printers won’t change.</p>
  `;
}
