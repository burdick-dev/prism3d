import { html, nothing } from "lit";
import { banner, field } from "./controls";
import type { ProviderEditor } from "./editor";
import { audience, type Draft, type Kind, kindLabel, type Provider } from "./provider-data";

type Form = { readonly kind: Kind; readonly editing?: Provider | undefined; readonly draft: Draft };
type Choice = { readonly kind: Kind; readonly by: "key" | "subscription" | "address"; readonly detail: string };

const native = "Native API · HTTPS · API key";
const kinds: readonly Choice[] = [
  { kind: "anthropic", by: "key", detail: native },
  { kind: "openai", by: "key", detail: native },
  { kind: "gemini", by: "key", detail: native },
  { kind: "xai", by: "key", detail: native },
  { kind: "chatgpt", by: "subscription", detail: "Subscription · Sign in with ChatGPT" },
  {
    kind: "openai_compatible",
    by: "address",
    detail: "Ollama, LM Studio, vLLM or OpenRouter · Address and optional key",
  },
];

const examples = [
  { name: "Ollama", address: "http://ollama:11434/v1" },
  { name: "LM Studio", address: "http://studio.local:1234/v1" },
  { name: "vLLM", address: "https://vllm.local:8443/v1" },
  { name: "OpenRouter", address: "https://openrouter.ai/api/v1" },
];

export function chooseKind(editor: ProviderEditor, connected: readonly Provider[]) {
  return html`<div class="ai-panel settings-page-ai-panel">
    <p class="ai-eyebrow settings-page-ai-eyebrow">Add a provider / Your profile</p>
    <h3 class="settings-page-ai-heading">Choose a provider</h3>
    <p class="quiet settings-page-ai-copy">Your profile · only you can use it</p>
    <ul class="ai-list settings-page-ai-list" aria-label="Provider kinds">
      ${kinds.map(({ kind, by, detail }) => {
        const taken = kind !== "openai_compatible" && connected.some((provider) => provider.kind === kind);
        return html`<li><button type="button" class="ai-row settings-page-ai-row"
          data-connects-by=${by} data-taken=${taken ? "connected" : nothing}
          ?disabled=${taken} @click=${() => editor.edit(kind)}>
          <span class="settings-page-ai-row-name">${kindLabel[kind]}</span>
          <span class="quiet">${taken ? "Already connected" : detail}</span>
        </button></li>`;
      })}
    </ul>
    <div class="actions settings-page-ai-actions">
      <button type="button" class="secondary" @click=${() => editor.list()}>Cancel</button>
    </div>
  </div>`;
}

function wording(kind: Kind, editing?: Provider) {
  const label = kindLabel[kind];
  return editing
    ? {
        heading: `Edit ${label} connection`,
        intro:
          "The provider kind cannot be changed. Leave the key empty to keep the saved key. A new address drops it.",
        submit: "Check and save",
        back: "Cancel",
      }
    : {
        heading: kind === "openai_compatible" ? "Connect to a compatible server" : `Connect to ${label}`,
        intro:
          "The connection is checked, and the provider is saved only if the check works. The key is never shown again.",
        submit: "Connect",
        back: "Change provider",
      };
}

export function connectForm(editor: ProviderEditor, form: Form, admin: boolean, hintId: string) {
  const { kind, editing, draft } = form;
  if (editor.busy) return connecting(editor, form);
  const words = wording(kind, editing);
  const compatible = kind === "openai_compatible";
  const change = (next: Partial<Draft>) => editor.draft(next);
  return html`<form class="ai-panel settings-page-ai-panel" novalidate
      @submit=${(event: SubmitEvent) => {
        event.preventDefault();
        void editor.connect();
      }}>
    <h3 class="settings-page-ai-heading">${words.heading}</h3>
    <p class="quiet settings-page-ai-copy">${whose(kind, admin, editing)}</p>
    <p class="settings-page-ai-copy">${words.intro}</p>
    ${compatible ? addressFields(draft.address, change) : nothing}
    ${field({
      label: compatible ? "API key (optional)" : "API key",
      type: "password",
      value: draft.key,
      hint: keyHint(compatible, admin, editing),
      hintId,
      edit: (key) => change({ key }),
    })}
    ${banner(editor.problem)}
    <div class="actions settings-page-ai-actions">
      <button type="submit">${words.submit}</button>
      <button type="button" class="secondary" @click=${() => editor.back(editing)}>${words.back}</button>
    </div>
  </form>`;
}

function addressFields(address: string, change: (next: Partial<Draft>) => void) {
  return html`<fieldset class="ai-examples settings-page-ai-examples">
      <legend class="settings-page-ai-examples-legend">Common servers</legend>
      ${examples.map(
        (example) => html`<button type="button" class="ai-row settings-page-ai-row"
        @click=${() => change({ address: example.address })}>
        <span class="settings-page-ai-row-name">${example.name}</span>
        <span class="quiet">${example.address}</span>
      </button>`,
      )}
    </fieldset>
    ${field({
      label: "Address",
      type: "url",
      value: address,
      placeholder: "http://ollama:11434/v1",
      edit: (address) => change({ address }),
    })}`;
}

function whose(kind: Kind, admin: boolean, editing?: Provider) {
  if (!admin) return audience(false);
  if (editing) return audience(editing.shared);
  return kind === "openai_compatible"
    ? "Your profile · or the workshop’s, for a local service with no key"
    : audience(false);
}

function keyHint(compatible: boolean, admin: boolean, editing?: Provider) {
  if (editing?.has_key) return "Leave empty to keep the saved key.";
  if (!compatible) return undefined;
  return admin
    ? "Leave empty if this server has no key. A local service with no key is shared with the workshop; you confirm that on the next step."
    : "Public servers can be keyless. Only Admins can add a shared local service without a key.";
}

export function confirmHost(editor: ProviderEditor, form: Form, admin: boolean) {
  if (editor.busy) return connecting(editor, form);
  // The host decides which address needs local-network confirmation, not the browser.
  const address = form.draft.address.trim();
  const shared = !form.draft.key.trim() && (form.editing?.shared ?? true);
  const back = () => editor.backToForm(form);
  if (shared && !admin) return askAdmin(address, back);
  return html`<div class="ai-panel settings-page-ai-panel">
    <h3 class="settings-page-ai-heading">Allow this address?</h3>
    <p class="ai-address settings-page-ai-address settings-page-ai-copy">${address}</p>
    <p class="quiet settings-page-ai-copy">${audience(shared)}</p>
    <div class="ai-warning settings-page-ai-warning">
      <p class="settings-page-ai-copy">Only allow a host you control. HTTP is unencrypted and only permitted for a confirmed private address.</p>
      ${
        shared
          ? html`<p class="settings-page-ai-copy">
        Confirming adds this as a shared local service: everyone in the workshop can choose its models. Only an
        Admin can add or remove it. A service that needs a key is never shared and stays private to your profile.
      </p>`
          : nothing
      }
    </div>
    <div class="actions settings-page-ai-actions">
      <button type="button" @click=${() => void editor.connect()}>Confirm host & connect</button>
      <button type="button" class="secondary" @click=${back}>Cancel</button>
    </div>
  </div>`;
}

function askAdmin(address: string, back: () => void) {
  return html`<div class="ai-panel settings-page-ai-panel">
    <p class="ai-eyebrow settings-page-ai-eyebrow">Private network / Admin only</p>
    <h3 class="settings-page-ai-heading">Ask an Admin to add this</h3>
    <p class="ai-address settings-page-ai-address settings-page-ai-copy">${address}</p>
    <p class="quiet settings-page-ai-copy">Shared local service · set up by an Admin</p>
    <p class="ai-warning settings-page-ai-warning">
      A local service with no key is shared with everyone in the workshop, so only an Admin can add it. Once an
      Admin has, you can choose its models like anyone else. A service that needs a key stays private to your
      profile, and you can connect that yourself.
    </p>
    <div class="actions settings-page-ai-actions">
      <button type="button" class="secondary" @click=${back}>Cancel</button>
    </div>
  </div>`;
}

function connecting(editor: ProviderEditor, { kind, editing }: Form) {
  return html`<div class="ai-panel settings-page-ai-panel">
    <h3 class="settings-page-ai-heading">Connecting to ${kindLabel[kind]}…</h3>
    <p class="settings-page-ai-copy" role="status" data-state=${editing ? "checking_change" : "checking_new"}>
      ${
        editing
          ? "Checking the connection. The working connection is left as it is unless the check works."
          : "Checking the connection. Nothing is saved yet."
      }
    </p>
    <div class="actions settings-page-ai-actions">
      <button type="button" class="secondary" @click=${() => editor.stop()}>Cancel</button>
    </div>
  </div>`;
}
