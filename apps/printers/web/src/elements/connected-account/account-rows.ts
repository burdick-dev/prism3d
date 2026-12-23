import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { type Accounts, PrusaError } from "../../settings/prusa-api";
import type { Problem } from "../../settings/prusa-notices";
import { banner } from "../../settings/view";
import type { Panel } from "./account-dialog";

export const statusLabels = { connected: "Connected", expired: "Sign-in expired", unavailable: "Unavailable" };

export function accountFeedback(error: Problem | undefined, notice: string | undefined) {
  if (error) return banner(error.message, error.code);
  return notice ? html`<p role="status">${notice}</p>` : nothing;
}

function signInFirst(ingressPath: string, document: Document) {
  return html`<fieldset class="connection-row community-account printers-connected-account-row" aria-label="Prusa Connect">
    <div><strong>Prusa Connect</strong>
      <p>Sign in to Prism3D first. A connected account belongs to one profile, even in an open workshop.</p>
      <p>Local printers, public search and manual imports still work without signing in.</p>
    </div>
    ${
      ingressPath
        ? nothing
        : html`<button type="button" class="secondary"
      @click=${() => document.defaultView?.location.assign("/login?next=%2Fsettings%3Fcategory%3Dgeneral%23connected-accounts")}>
      Sign in to Prism3D</button>`
    }
  </fieldset>`;
}

export type Unavailable = "guest" | "load-failed" | undefined;

export function unavailableAccounts(
  value: ReadValue<Accounts> | undefined,
  unavailable: Unavailable,
  ingressPath: string,
  document: Document,
  retry: () => void,
) {
  if (
    unavailable === "guest" ||
    value?.status === "signed-out" ||
    (value?.status === "failed" && value.error instanceof PrusaError && value.error.status === 401)
  ) {
    return signInFirst(ingressPath, document);
  }
  if (unavailable === "load-failed" || value?.status === "failed") {
    return html`<div class="connection-row printers-connected-account-row">${banner("Could not load your Prusa connections. Try again.", "load_failed")}
      <button type="button" class="secondary" @click=${retry}>Retry</button></div>`;
  }
  return html`<p role="status">Loading Prusa accounts…</p>`;
}

export function accountRows(accounts: Accounts, show: (panel: Panel, opener: EventTarget | null) => void) {
  const another = accounts.connections.length > 0;
  const name = another && accounts.enabled ? "Another Prusa account" : "Prusa Connect";
  return html`${accounts.connections.map(
    (account) => html`
    <fieldset class="connection-row printers-connected-account-row" aria-label=${account.name}>
      <div><strong>${account.name}</strong><p>Prusa Connect · ${statusLabels[account.status]}</p></div>
      <button type="button" class="secondary" @click=${(e: Event) => show({ mode: "manage", account }, e.currentTarget)}>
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
      @click=${(e: Event) => show({ mode: "connect" }, e.currentTarget)}>Connect</button>`
        : nothing
    }
  </fieldset>`;
}
