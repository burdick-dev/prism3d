import { html, nothing } from "lit";
import { until } from "../people/roster";
import type { Notice } from "./changes";
import type { Connection } from "./resources";

export function tokenInfo(connection: Connection | null, product: string, busy: boolean, forget: () => void) {
  if (!connection)
    return html`<p class="hint">
    No token, so the allowlist takes addresses typed by hand. Putting ${product} itself on your tailnet needs no token: see the Tailscale guide.
  </p>`;
  return html`<div class="settings-page-network-shown">
    <p>${product} reads your tailnet's devices with the token you saved. It isn't shown again.</p>
    <div class="settings-page-network-value">
      <div><p class="settings-page-network-value-label">Tailnet</p><code class="settings-page-network-code">${tailnetLine(connection)}</code></div>
      <button type="button" class="secondary" ?disabled=${busy} @click=${forget}>Remove token</button>
    </div>
  </div>`;
}

export function editTokenForm(
  product: string,
  busy: boolean,
  problem: Notice | undefined,
  cancel: () => void,
  save: (secret: string, clientId: string) => void,
) {
  const submit = (event: Event) => {
    event.preventDefault();
    if (!(event.currentTarget instanceof HTMLFormElement)) return;
    const data = new FormData(event.currentTarget);
    save(String(data.get("secret") ?? "").trim(), String(data.get("client") ?? "").trim());
  };
  return html`<form class="settings-page-network-form" @submit=${submit}>
    <div class="settings-page-network-fields">
      <label class="field">Access token or OAuth client secret
        <input type="password" name="secret" autocomplete="off" spellcheck="false">
      </label>
      <label class="field">OAuth client ID, only for an OAuth client
        <input name="client" autocomplete="off" spellcheck="false">
      </label>
      <p class="hint">Make one in Tailscale's admin console that can read devices and nothing else. For an OAuth client,
        give its ID too; for an access token, leave the ID empty. ${product} checks it with Tailscale before saving it,
        and never shows it again.</p>
    </div>
    ${problem ? html`<p class="banner" role="alert" data-code=${problem.code}>${problem.message}</p>` : nothing}
    <div class="actions settings-page-network-actions">
      <button type="submit" ?disabled=${busy}>Save</button>
      <button type="button" class="secondary" ?disabled=${busy} @click=${cancel}>Cancel</button>
    </div>
  </form>`;
}

export function tailnetLine(connection: Connection, now: number = Date.now()): string {
  const devices = connection.devices === 1 ? "1 device" : `${connection.devices} devices`;
  const read = connection.read_at ? `read ${ago(connection.read_at, now)}` : "not read yet";
  return [connection.tailnet ?? "Your tailnet", devices, read].join(" · ");
}

function ago(time: string, now: number) {
  const minutes = Math.floor((now - Date.parse(time)) / 60_000);
  if (minutes < 1) return "just now";
  if (minutes === 1) return "a minute ago";
  if (minutes < 60) return `${minutes} minutes ago`;
  return until(time);
}
