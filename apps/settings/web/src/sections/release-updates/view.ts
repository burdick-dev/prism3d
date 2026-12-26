import { html, nothing } from "lit";
import type { Release, Result } from "./api";

const EXPLANATION = html`<p class="settings-page-release-muted">Prism3D can ask whether a newer release has been published.
  It asks only when an Admin chooses Check now.</p>`;
const NO_INSTALL = html`<p class="settings-page-release-small">Prism3D does not download, install or restart anything.
  Upgrading is done by whoever runs this server.</p>`;

export function toggle(enabled: boolean | null, disabled = true, change?: () => void) {
  return html`<div class="settings-page-release-row">
    <div>
      <p class="settings-page-release-label">Check for new releases</p>
      <p class="settings-page-release-small">${enabled === null ? "Admin only" : enabled ? "On" : "Off"}</p>
    </div>
    <button type="button" class="switch settings-page-release-switch" role="switch" aria-label="Check for new releases"
      aria-checked=${enabled ? "true" : "false"} ?disabled=${disabled} @click=${change}></button>
  </div>`;
}

export function off(cleared: boolean) {
  return cleared
    ? html`<p class="settings-page-release-muted" role="status" data-state="cleared">Release checks are off.
        The last result was removed from this workshop.</p>
        <p class="settings-page-release-small">Nothing is requested while this is off.</p>`
    : html`${EXPLANATION}<p class="settings-page-release-small">Off by default. Only an Admin can turn this on.</p>`;
}

export function consent(busy: boolean, enable: () => void, cancel: () => void) {
  return html`
    <p class="settings-page-release-label">Turn on release checks?</p>
    ${EXPLANATION}
    <div class="settings-page-release-panel">
      <h3 class="settings-page-release-title">What is requested</h3>
      <ul class="settings-page-release-list">
        <li>The public list of Prism3D releases on GitHub Releases. The request is the same for every workshop.</li>
        <li>It goes from this server to GitHub. GitHub sees this server’s network address, as with any web request.</li>
      </ul>
    </div>
    <div class="settings-page-release-panel">
      <h3 class="settings-page-release-title">What is not sent</h3>
      <ul class="settings-page-release-list">
        <li>No sign-in details, tokens or other credentials.</li>
        <li>Nothing about this workshop, its people, printers or files.</li>
        <li>Not which product, channel or version is installed. Prism3D compares versions here, on this server.</li>
      </ul>
    </div>
    ${NO_INSTALL}
    <div class="settings-page-release-actions">
      <button class="settings-page-release-action" type="button" ?disabled=${busy} @click=${enable}>Turn on</button>
      <button class="settings-page-release-action secondary" type="button" ?disabled=${busy} @click=${cancel}>Cancel</button>
    </div>`;
}

function guidance({ notes, upgrade }: Release) {
  return html`
    <a class="settings-page-release-notes" href=${notes} target="_blank" rel="noopener noreferrer">
      Release notes <span aria-hidden="true">↗</span>
    </a>
    <div class="settings-page-release-panel">
      <h3 class="settings-page-release-title">Before you upgrade</h3>
      <ul class="settings-page-release-list">
        ${upgrade.backup_required ? html`<li>Back up the workshop first.</li>` : nothing}
        ${upgrade.breaking_changes ? html`<li>This release includes breaking changes.</li>` : nothing}
        <li>${upgrade.supported_from.length ? `Supported from: ${upgrade.supported_from.join(", ")}.` : "Fresh install only."}</li>
        <li>Migration: ${upgrade.migration}</li>
        <li>${upgrade.manual_steps}</li>
        <li>Recovery: ${upgrade.recovery}</li>
      </ul>
    </div>
    ${NO_INSTALL}`;
}

function summary(result: Result, installed: string) {
  const { stale } = result;
  const checked = new Date(result.checked_at).toLocaleString(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  });
  const version = result.update
    ? html`Version <span>${result.update.version}</span> has been published`
    : "This workshop is on the latest release";
  return html`<div role="status" data-state=${stale ? "stale" : result.update ? "available" : "current"}>
    <p class="settings-page-release-label">${stale ? "Last check is out of date. Check again for a current result." : version}</p>
    <p class="settings-page-release-small">Installed ${installed} · Checked <time datetime=${result.checked_at}>${checked}</time></p>
  </div>`;
}

type CheckState = "checking" | "failed" | "idle";

function actionLabel(state: CheckState, result: Result | null) {
  if (state === "failed") return "Try again";
  return result ? "Check again" : "Check now";
}

export function checks(installed: string, result: Result | null, state: CheckState, busy: boolean, check: () => void) {
  const previous = result ? summary(result, installed) : nothing;
  const update = result?.stale ? null : result?.update;
  return html`
    <div class="settings-page-release-row">
      ${state === "idle" && result ? previous : checkStatus(state)}
      <button type="button" class="settings-page-release-action secondary" ?disabled=${busy} @click=${check}>
        ${actionLabel(state, result)}
      </button>
    </div>
    ${state !== "idle" ? previous : nothing}
    ${update ? guidance(update) : nothing}`;
}

function checkStatus(state: CheckState) {
  if (state === "failed") {
    return html`<div role="alert" data-code="check_failed">
      <p class="settings-page-release-label">Could not reach GitHub Releases</p>
      <p class="settings-page-release-small">This server may be offline, or the request was blocked.
        Nothing else is affected, and Help still works offline.</p>
    </div>`;
  }
  if (state === "checking") {
    return html`<div role="status" data-state="checking">
      <p class="settings-page-release-label">Checking GitHub Releases…</p><p class="settings-page-release-small">This takes a few seconds.</p>
    </div>`;
  }
  return html`<div role="status" data-state="unchecked">
    <p class="settings-page-release-label">Not checked yet</p><p class="settings-page-release-small">Nothing is requested until you choose Check now.</p>
  </div>`;
}
