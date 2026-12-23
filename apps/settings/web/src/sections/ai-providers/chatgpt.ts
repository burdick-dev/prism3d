import { html, nothing } from "lit";
import { banner, field } from "./controls";
import type { ProviderEditor } from "./editor";
import { audience, manageUsage, type Problem } from "./provider-data";
import type { ChatgptFlow } from "./sign-in";

export function chatgpt(editor: ProviderEditor, flow: ChatgptFlow) {
  if (flow.step.at === "finishing") return finishing(flow);
  if (flow.step.at === "paste") return paste(flow, flow.step.address, flow.step.failure, editor.problem);
  return html`<div class="ai-panel settings-page-ai-panel">
    <p class="ai-eyebrow settings-page-ai-eyebrow">Subscription / Sign in with ChatGPT</p>
    <h3 class="settings-page-ai-heading">${flow.replacing ? "Sign in to ChatGPT again" : "Connect ChatGPT"}</h3>
    <p class="quiet settings-page-ai-copy">${audience(false)}</p>
    <p class="settings-page-ai-copy">
      Prism3D uses your ChatGPT plan for your own requests only. Nobody else in the workshop can use it; you can cap
      Prism3D’s weekly share in ChatGPT.
    </p>
    <p class="quiet settings-page-ai-copy">
      Opening sign-in starts a new tab at ChatGPT. After you approve Prism3D there, the browser is sent to an address
      on its own computer, which won’t load because the app runs on your server. You copy that address back here to
      finish. Nothing is saved until the sign-in completes. This is separate from an OpenAI API key connection. Both
      can be connected.
    </p>
    ${unopened(flow)}
    <div class="actions settings-page-ai-actions">
      ${openAction(flow, false)}
      <button type="button" class="secondary" @click=${() => editor.back(flow.replacing)}>
        ${flow.replacing ? "Cancel" : "Change provider"}
      </button>
    </div>
  </div>`;
}

function unopened(flow: ChatgptFlow) {
  return banner(flow.link.status === "failed" ? flow.link.problem : undefined);
}

function openAction(flow: ChatgptFlow, again: boolean) {
  const label = again ? "Open sign-in again" : "Continue with ChatGPT";
  const tone = again ? "secondary settings-page-ai-link-secondary" : "";
  if (flow.link.status === "failed")
    return html`<button type="button" class=${again ? "secondary" : ""} @click=${() => void flow.renew()}>Try again</button>`;
  if (flow.link.status === "loading")
    return html`<span class="ai-link-button settings-page-ai-link-button settings-page-ai-link-secondary disabled" aria-disabled="true">
      ${label}
    </span>`;
  return html`<a class="ai-link-button settings-page-ai-link-button ${tone}" href=${flow.link.address}
    target="_blank" rel="noreferrer" @click=${again ? nothing : () => flow.paste()}>${label}</a>`;
}

function paste(flow: ChatgptFlow, address: string, failure?: Problem, unread?: Problem) {
  return html`<form class="ai-panel settings-page-ai-panel" novalidate
    @submit=${(event: SubmitEvent) => {
      event.preventDefault();
      void flow.submit();
    }}>
    <p class="ai-eyebrow settings-page-ai-eyebrow">Signing in / Nothing saved yet</p>
    <h3 class="settings-page-ai-heading">Finish signing in at ChatGPT</h3>
    <p class="quiet settings-page-ai-copy">${audience(false)}</p>
    <p class="settings-page-ai-copy">
      After you approve Prism3D, your browser opens a page that doesn’t load. Copy its address and paste it here.
    </p>
    ${banner(failure)} ${unopened(flow)} ${banner(unread)}
    ${field({
      label: "Address of the page that didn’t load",
      value: address,
      placeholder: "http://127.0.0.1:1455/auth/callback?code=…",
      edit: (value) => flow.paste(value),
    })}
    <div class="actions settings-page-ai-actions">
      ${
        failure?.code === "usage_limit"
          ? usageLink(false)
          : html`<button type="submit" ?disabled=${!address.trim() || flow.link.status !== "ready"}>Finish sign-in</button>`
      }
      ${openAction(flow, true)}
      <button type="button" class="secondary" @click=${() => flow.open()}>Cancel</button>
    </div>
  </form>`;
}

function finishing(flow: ChatgptFlow) {
  return html`<div class="ai-panel settings-page-ai-panel">
    <p class="ai-eyebrow settings-page-ai-eyebrow">Signing in / Nothing saved yet</p>
    <h3 class="settings-page-ai-heading" role="status" data-state="chatgpt_finishing">Signing in to ChatGPT…</h3>
    <p class="quiet settings-page-ai-copy">Your profile</p>
    <p class="settings-page-ai-copy">Finishing the sign-in with the address you pasted. Nothing is saved yet.</p>
    <div class="actions settings-page-ai-actions">
      <button type="button" @click=${() => flow.stop()}>Cancel</button>
    </div>
  </div>`;
}

export function usageLink(secondary: boolean) {
  return html`<a class="ai-link-button settings-page-ai-link-button ${secondary ? "secondary settings-page-ai-link-secondary" : ""}"
    href=${manageUsage} target="_blank" rel="noreferrer">Manage usage ↗</a>`;
}
