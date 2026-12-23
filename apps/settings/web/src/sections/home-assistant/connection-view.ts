import { html, nothing, svg, type TemplateResult } from "lit";
import type { Saved, Status } from "./connection-api";
import { banner, inputValue } from "./view";

export type Draft = { url: string; token: string; replacing: boolean };
export const emptyDraft: Draft = { url: "", token: "", replacing: false };

export function normalizeUrl(value: string) {
  const url = URL.parse(value.trim());
  if (!url || !["http:", "https:"].includes(url.protocol) || url.username || url.password || /[?#]/.test(url.href)) {
    return null;
  }
  return url.href.replace(/\/+$/, "");
}

type Form = {
  id: string;
  draft: Draft;
  editing: boolean;
  canKeep: boolean;
  busy: boolean;
  notice: TemplateResult | typeof nothing;
  change: (draft: Partial<Draft>) => void;
  save: () => void;
  cancel: () => void;
};

export function connectionForm(form: Form) {
  const { id, draft, editing, busy, change } = form;
  return html`
    <form class="ha-connection-form settings-page-ha-form" novalidate
      @submit=${(event: Event) => {
        event.preventDefault();
        form.save();
      }}>
      <div class="field settings-page-ha-field">
        <label class="settings-page-ha-label" for=${`${id}-url`}>Home Assistant URL</label>
        <input class="settings-page-ha-input" id=${`${id}-url`} type="url" .value=${draft.url}
          placeholder="https://homeassistant.example" autocomplete="off" ?disabled=${busy}
          @input=${(event: Event) => change({ url: inputValue(event) })}>
      </div>
      ${
        normalizeUrl(draft.url)?.startsWith("http://")
          ? html`<p class="ha-connection-warning settings-page-ha-warning" role="alert" data-error="unencrypted_http">
          Warning: The Home Assistant access token travels unencrypted over HTTP. Use HTTP only on a trusted LAN. HTTPS is
          required across untrusted networks.
        </p>`
          : nothing
      }
      ${tokenField(form)}
      ${form.notice}
      <div class="actions settings-page-ha-actions">
        ${
          editing
            ? html`<button type="button" class="secondary settings-page-ha-secondary" ?disabled=${busy} @click=${form.cancel}>Cancel</button>`
            : nothing
        }
        <button type="submit" class="settings-page-ha-primary" ?disabled=${busy}>${busy ? "Checking…" : "Test and save"}</button>
      </div>
    </form>`;
}

function tokenField({ id, canKeep, draft, busy, change }: Form) {
  const hint = `${id}-token-hint`;
  return html`<div class="ha-token-row settings-page-ha-token-row">
      ${
        !canKeep || draft.replacing
          ? html`<div class="field settings-page-ha-field settings-page-ha-token-field">
            <label class="settings-page-ha-label" for=${`${id}-token`}>${canKeep ? "New access token" : "Access token"}</label>
            <input class="settings-page-ha-input" id=${`${id}-token`} type="password" .value=${draft.token} autocomplete="new-password"
              placeholder=${canKeep ? "Paste the new long-lived token" : nothing}
              aria-describedby=${canKeep ? nothing : hint} ?disabled=${busy}
              @input=${(event: Event) => change({ token: inputValue(event) })}>
            ${
              canKeep
                ? nothing
                : html`<p class="hint settings-page-ha-hint" id=${hint}>
                Enter a long-lived access token from Home Assistant. It is not shown again after saving.
              </p>`
            }
          </div>`
          : html`<span class="ha-secret-label settings-page-ha-secret-label">Access token</span>`
      }
      ${
        canKeep
          ? html`<div class="saved-connection-secret settings-page-ha-saved-secret">
            ${draft.replacing ? nothing : html`<span>Saved token will be kept</span>`}
            <button type="button" class="saved-connection-link settings-page-ha-link" ?disabled=${busy}
              @click=${() => change({ token: "", replacing: !draft.replacing })}>
              ${draft.replacing ? "Keep saved token" : "Replace token"}
            </button>
          </div>`
          : nothing
      }
    </div>`;
}

const labels = {
  unchecked: "Connection saved",
  checking: "Checking…",
  connected: "Connected",
  not_connected: "Not connected",
  disconnected: "Disconnected",
};

export function connectionState(status: Status, automatic = false) {
  const { state } = status;
  const attention = needsAttention(state);
  const connected = state === "connected";
  return html`<div class="saved-connection-state settings-page-ha-state ${state}">
    ${!automatic && (connected || attention) ? bolt(attention) : nothing}
    <strong class="settings-page-ha-state-label">${automatic && state === "disconnected" ? "Disconnected · retrying" : labels[state]}</strong>
    ${connected ? html`<span class="saved-connection-time settings-page-ha-time">${statusTime(status.checkedAt, true)}</span>` : nothing}
  </div>`;
}

type Summary = {
  saved: Saved;
  statusId: string;
  busy: boolean;
  testing: boolean;
  standalone: boolean;
  notice: TemplateResult | typeof nothing;
  test: () => void;
  edit: () => void;
  remove: (event: Event) => void;
};

export function savedSummary({ saved, statusId, busy, testing, standalone, notice, test, edit, remove }: Summary) {
  const status: Status = testing ? { state: "checking" } : saved.status;
  const attention = needsAttention(status.state);
  const disabled = busy || status.state === "checking";
  return html`<div class="saved-connection settings-page-ha-saved">
    <div class="saved-connection-summary settings-page-ha-summary">
      <div class="saved-connection-status settings-page-ha-status" id=${statusId} role="status" data-state=${status.state}>
        <span class="saved-connection-label settings-page-ha-label">Status</span>
        ${connectionState(status)}
        ${attention ? connectionProblem(status) : nothing}
      </div>
      ${attention ? details(saved.url) : nothing}
    </div>
    ${notice === nothing ? statusNotice(saved.status.state, standalone) : notice}
    <div class="saved-connection-actions settings-page-ha-saved-actions">
      <button type="button" class="secondary settings-page-ha-secondary" ?disabled=${disabled} @click=${test}>
        ${status.state === "disconnected" ? "Try now" : "Test connection"}
      </button>
      <button type="button" class=${attention ? "primary settings-page-ha-primary" : "secondary settings-page-ha-secondary"} ?disabled=${disabled} @click=${edit}>
        Edit connection
      </button>
    </div>
    <button type="button" class="saved-connection-link settings-page-ha-link" ?disabled=${disabled} @click=${remove}>Remove connection</button>
  </div>`;
}

function needsAttention(state: Status["state"]) {
  return state === "disconnected" || state === "not_connected";
}

function connectionProblem(status: Status) {
  const retrying = status.state === "disconnected";
  const reason = status.reason ?? (retrying ? "The connection stopped answering" : "Check the saved connection.");
  return html`<p class="saved-connection-problem settings-page-ha-problem">
    <span>${reason}</span>
    ${retrying ? html`${statusTime(status.disconnectedAt, false, " ")} · Trying again` : statusTime(status.checkedAt, true, " · ")}
  </p>`;
}

function statusNotice(state: Status["state"], standalone: boolean) {
  if (state === "not_connected") {
    return banner(
      "The saved connection has not been changed. Edit the connection to check the address or replace the token.",
    );
  }
  if (state !== "disconnected") return nothing;
  return banner(
    standalone
      ? "Readings from Home Assistant are paused. Your inventory keeps working. Filament keeps trying to reconnect; nothing needs to be saved again."
      : "Sensor readings and plug controls from Home Assistant may be unavailable. Prism3D will keep checking; nothing needs to be saved again.",
  );
}

function details(url: string) {
  return html`<div class="saved-connection-details settings-page-ha-diagnostics">
    <dl class="ha-details settings-page-ha-details">
      <div><dt class="settings-page-ha-label">Home Assistant URL</dt><dd class="settings-page-ha-value">${url}</dd></div>
      <div class="settings-page-ha-detail-line"><dt class="settings-page-ha-label">Access token</dt><dd class="settings-page-ha-value settings-page-ha-hint">Saved · never shown again</dd></div>
    </dl>
  </div>`;
}

function bolt(cut: boolean) {
  return html`<svg class=${`settings-page-ha-indicator${cut ? " disconnected" : " connected"}`} aria-hidden="true" viewBox="0 0 16 16" width="16" height="16">
    <path fill="currentColor" d="M9.6 1 3 9h4l-.6 6 6.6-8h-4L9.6 1Z"></path>
    ${cut ? svg`<path stroke="currentColor" stroke-width="1.4" stroke-linecap="round" d="m2 2 12 12"></path>` : nothing}
  </svg>`;
}

const relative = new Intl.RelativeTimeFormat("en", { numeric: "always", style: "short" });

function statusTime(at?: string | null, checked = false, separator = "") {
  if (!at) return nothing;
  const timestamp = Date.parse(at);
  if (!Number.isFinite(timestamp)) return nothing;
  const minutes = Math.max(0, Math.floor((Date.now() - timestamp) / 60_000));
  return html`${separator}<time datetime=${at}>${checked ? "Checked " : ""}${relativeTime(minutes)}</time>`;
}

function relativeTime(minutes: number) {
  if (minutes === 0) return "just now";
  if (minutes < 60) return relative.format(-minutes, "minute");
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? relative.format(-hours, "hour") : relative.format(-Math.floor(hours / 24), "day");
}
