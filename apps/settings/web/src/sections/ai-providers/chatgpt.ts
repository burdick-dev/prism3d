import { html, nothing } from "lit";
import type { providerApi } from "./api";
import { audience, banner, field } from "./controls";
import type { ProviderEditor } from "./editor";
import type { Problem, Provider } from "./responses";

export const manageUsage = "https://chatgpt.com/settings/usage";

type Link =
  | { readonly status: "loading" }
  | { readonly status: "ready"; readonly address: string }
  | { readonly status: "failed"; readonly problem: Problem };
type Step =
  | { readonly at: "open" }
  | { readonly at: "finishing" }
  | { readonly at: "paste"; readonly address: string; readonly failure?: Problem | undefined };

type FinishOutcome = Awaited<ReturnType<ReturnType<typeof providerApi>["finish"]>>;
type Unfinished = Exclude<FinishOutcome, { status: "ok" }>;

type Actions = {
  readonly update: () => void;
  readonly current: () => boolean;
  readonly signIn: () => void;
  readonly saved: (provider: Provider) => void;
  readonly settled: (why?: Problem) => Promise<boolean>;
};

/** The host opens an attempt. Only the address deliberately pasted by the person finishes it. */
export class ChatgptFlow {
  link: Link = { status: "loading" };
  step: Step = { at: "open" };
  private start: AbortController | undefined;
  private finish: AbortController | undefined;
  private active = true;

  constructor(
    private readonly api: ReturnType<typeof providerApi>,
    readonly replacing: Provider | undefined,
    private readonly actions: Actions,
  ) {}

  dispose() {
    this.active = false;
    this.start?.abort();
    this.finish?.abort();
  }

  private current() {
    return this.active && this.actions.current();
  }

  async renew() {
    if (this.start || !this.current()) return;
    const controller = new AbortController();
    this.start = controller;
    this.link = { status: "loading" };
    this.actions.update();
    const result = await this.api.start(this.replacing, controller.signal);
    this.start = undefined;
    if (!this.current()) return;
    if (result.status === "ok") this.link = { status: "ready", address: result.data };
    if (result.status === "failed") {
      this.link = { status: "failed", problem: result.problem };
      if (result.http === 401) this.actions.signIn();
    }
    this.actions.update();
  }

  open() {
    this.step = { at: "open" };
    this.actions.update();
  }

  paste(address = "") {
    this.step = { at: "paste", address };
    this.actions.update();
  }

  stop() {
    this.finish?.abort();
  }

  get finishableAddress() {
    if (this.step.at !== "paste" || this.link.status !== "ready" || this.step.failure?.code === "usage_limit")
      return "";
    return this.step.address.trim();
  }

  async submit() {
    const address = this.finishableAddress;
    if (!address || !this.current()) return;
    const controller = new AbortController();
    this.finish = controller;
    this.step = { at: "finishing" };
    this.actions.update();
    const outcome = await this.api.finish(address, controller.signal);
    this.finish = undefined;
    await this.handleFinish(outcome);
  }

  private async handleFinish(outcome: FinishOutcome) {
    if (!this.current()) return;
    if (outcome.status === "ok") return this.actions.saved(outcome.data);
    if (await this.reconcile(outcome)) return;
    if (!this.current()) return;
    if (outcome.status === "failed" && outcome.http === 401) return this.actions.signIn();
    this.step = { at: "paste", address: "", failure: finishFailure(outcome) };
    // The previous attempt is single-use, even if the finish was refused or stopped.
    await this.renew();
  }

  private reconcile(outcome: Unfinished) {
    if (outcome.status === "stopped") return this.actions.settled();
    if (outcome.problem.code === "provider_changed") return this.actions.settled(outcome.problem);
    return false;
  }
}

function finishFailure(outcome: Unfinished) {
  if (outcome.status === "stopped") return undefined;
  const { problem, http } = outcome;
  return http ? { ...problem, message: `${problem.message} Nothing was saved.` } : problem;
}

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
          : html`<button type="submit" ?disabled=${!flow.finishableAddress}>Finish sign-in</button>`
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
