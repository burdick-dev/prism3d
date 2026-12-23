import { html, nothing } from "lit";
import { manageUsage, usageLink } from "./chatgpt";
import { audience, banner, providerName } from "./controls";
import type { ProviderEditor } from "./editor";
import { kindLabel, type Problem, type Provider, type Providers } from "./responses";

const learnMore = "https://help.openai.com";
const settingsKeyHelp =
  "This server cannot keep a provider key: it has no settings key, or not the one saved keys were sealed with. An Admin can fix this; the server’s log says which. A shared local service that needs no key still works.";

export function providerList(saved: Providers, editor: ProviderEditor, stale: Problem | undefined) {
  return html`<div class="ai-panel settings-page-ai-panel">
    ${
      stale
        ? html`${banner(stale)}
      <button type="button" class="secondary" ?disabled=${editor.busy} @click=${() => void editor.retry()}>Read again</button>`
        : nothing
    }
    ${connections(saved.providers, editor)}
    ${saved.keeps_keys ? nothing : html`<p class="ai-warning settings-page-ai-warning" data-warning="no_settings_key">${settingsKeyHelp}</p>`}
    <div class="actions settings-page-ai-actions">
      <button type="button" ?disabled=${editor.busy} @click=${() => void editor.choose()}>Add a provider</button>
    </div>
  </div>`;
}

function connections(providers: readonly Provider[], editor: ProviderEditor) {
  if (providers.length === 0)
    return html`<p class="settings-page-ai-copy">No AI provider is connected. Invoice import can read with one once it is.</p>`;
  return html`<ul class="ai-list settings-page-ai-list" aria-label="Connected providers">
    ${providers.map((provider) => {
      const status = saved(provider);
      return html`<li><button class="ai-row settings-page-ai-row" type="button" data-saved=${status.kept}
        ?disabled=${editor.busy} @click=${() => editor.open(provider)}>
        <span class="settings-page-ai-row-name">${providerName(provider)}</span>
        <span class="quiet">${status.says}</span>
      </button></li>`;
    })}
  </ul>`;
}

function saved(provider: Provider) {
  if (provider.shared) return { kept: "shared", says: "Shared local service · No key · Everyone can use it" };
  if (provider.kind === "chatgpt") return { kept: "sign_in", says: "Signed in" };
  return provider.has_key ? { kept: "key", says: "Key saved" } : { kept: "none", says: "No key" };
}

type Details = Extract<ProviderEditor["view"], { at: "provider" }>;

export function providerDetails(view: Details, editor: ProviderEditor, admin: boolean, id: string) {
  const { provider, dialog } = view;
  const kept = keeping(provider);
  return html`<div class="ai-panel settings-page-ai-panel">
    <h3 class="settings-page-ai-heading">${providerName(provider)}</h3>
    <p class="quiet settings-page-ai-copy">${audience(provider.shared)}</p>
    ${dialog === "remove" ? nothing : banner(editor.problem)}
    ${connectionStatus(view, kept)}
    <p class="settings-page-ai-copy">${kept.about}</p>
    ${management(view, editor, admin, id, kept.change)}
    ${dialog === "plan" ? planNotice(view, editor, id) : nothing}
  </div>`;
}

function connectionStatus({ checked }: Details, kept: ReturnType<typeof keeping>) {
  return html`<dl class="ai-details settings-page-ai-details">
    <dt class="settings-page-ai-detail-label">${kept.what}</dt>
    <dd class="settings-page-ai-copy">${kept.saved}</dd>
    ${
      checked
        ? html`<dt class="settings-page-ai-detail-label">Check</dt>
      <dd class="settings-page-ai-copy" role="status" data-state="checked">${kept.checked}</dd>`
        : nothing
    }
  </dl>
  ${
    kept.links
      ? html`<p class="ai-links settings-page-ai-links">
    <a href=${manageUsage} target="_blank" rel="noreferrer">Manage usage ↗</a>
    <a href=${learnMore} target="_blank" rel="noreferrer">Learn more ↗</a>
  </p>`
      : nothing
  }`;
}

function management(view: Details, editor: ProviderEditor, admin: boolean, id: string, changeLabel: string) {
  const { provider, dialog } = view;
  const canManage = admin || !provider.shared;
  return html`
    <div class="actions settings-page-ai-actions">
      <button type="button" @click=${() => editor.list()}>Done</button>
      ${
        canManage
          ? html`
        <button type="button" class="secondary" @click=${() => editor.edit(provider.kind, provider)}>${changeLabel}</button>
        <button type="button" class="secondary" @click=${() => editor.askRemove(view)}>Remove provider</button>`
          : nothing
      }
    </div>
    ${canManage && dialog === "remove" ? removeDialog(view, editor, id) : nothing}`;
}

const shared =
  "This local service is shared with the workshop. Each person chooses their own models in Settings → Filament. Removing it removes it for everyone.";

function about(replaces: string) {
  return `This connects the provider for you only. You choose your models in Settings → Filament.${replaces} Removing it affects only you.`;
}

function removing(provider: Provider) {
  if (provider.shared)
    return "This shared local service is removed for everyone in the workshop. Invoice-model choices on it are removed for everyone who chose one. If that removes someone’s preferred model, their backup becomes the preferred model.";
  const what = provider.kind === "chatgpt" ? "sign-in" : "key";
  return `You stop using this connection, and its saved ${what} is deleted. Your invoice-model choices on it are removed. If that removes your preferred model, your backup becomes the preferred model. Nobody else is affected.`;
}

function keeping(provider: Provider) {
  if (provider.kind === "chatgpt") {
    return {
      what: "Sign-in",
      saved: "Signed in · not shown again",
      checked: "Saved after a successful sign-in",
      change: "Sign in again",
      about: about(" Sign in again replaces the saved sign-in only once the new one completes."),
      links: true,
    };
  }
  return {
    what: "Key",
    saved: provider.has_key ? "Key saved · not shown again" : "No key",
    checked: "Saved after a successful check",
    change: "Edit connection",
    about: provider.shared ? shared : about(""),
    links: false,
  };
}

function removeDialog(view: Details, editor: ProviderEditor, id: string) {
  const cancel = () => editor.closeDialog(view);
  return html`<dialog class="dialog settings-page-ai-dialog" role="alertdialog" aria-modal="true"
    aria-labelledby=${`${id}-dialog-title`} aria-describedby=${`${id}-dialog-description`}
    @cancel=${(event: Event) => {
      event.preventDefault();
      cancel();
    }}
    @click=${(event: MouseEvent) => {
      if (event.target === event.currentTarget) cancel();
    }}>
    <div class="dialog-body settings-page-ai-dialog-body">
      <h2 id=${`${id}-dialog-title`} class="settings-page-ai-dialog-title">Remove ${kindLabel[view.provider.kind]}?</h2>
      <p id=${`${id}-dialog-description`} class="settings-page-ai-dialog-copy">${removing(view.provider)}</p>
      ${banner(editor.problem)}
      <div class="actions settings-page-ai-dialog-actions">
        <button type="button" class="secondary" autofocus @click=${cancel}>Cancel</button>
        <button type="button" class="danger" ?disabled=${editor.busy} @click=${() => void editor.remove(view.provider)}>
          ${editor.busy ? "Removing…" : "Remove provider"}
        </button>
      </div>
    </div>
  </dialog>`;
}

function planNotice(view: Details, editor: ProviderEditor, id: string) {
  const done = () => editor.closeDialog(view);
  return html`<dialog class="dialog ai-notice settings-page-ai-dialog" aria-labelledby=${`${id}-plan-title`}
    @cancel=${(event: Event) => {
      event.preventDefault();
      done();
    }}>
    <div class="dialog-body settings-page-ai-dialog-body">
      <h2 id=${`${id}-plan-title`} class="settings-page-ai-dialog-title" tabindex="-1" data-ai-focus>You’re using your ChatGPT plan</h2>
      <p class="settings-page-ai-dialog-copy">
        Prism3D’s requests use your ChatGPT plan’s included usage. You can see and limit Prism3D’s share in ChatGPT’s
        settings.
      </p>
      <div class="actions settings-page-ai-dialog-actions">
        ${usageLink(true)}
        <button type="button" @click=${done}>Got it</button>
      </div>
    </div>
  </dialog>`;
}
