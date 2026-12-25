import { type BrowserRuntime, ResourceController, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { learnMore } from "../../../../../../shared/web/src/help/controls";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { settingsHelp } from "../../../manifest.json";
import { settingsRuntime } from "../../settings-runtime";
import { providerApi } from "./api";
import { chatgpt } from "./chatgpt";
import { chooseKind, confirmHost, connectForm } from "./connect";
import { banner, ProviderModal } from "./controls";
import { ProviderEditor } from "./editor";
import { providerDetails, providerList } from "./providers";
import { accessLost, aiProviders, type Problem, type Providers, readFailed } from "./responses";
import "./ai-providers.css";

let nextId = 0;

function sameProfile(expected: Session, received: Session | null) {
  const access = expected.access;
  const actual = received?.access;
  return (
    expected.epoch === received?.epoch &&
    access.role !== "guest" &&
    actual?.role !== "guest" &&
    actual?.role === access.role &&
    actual.profile === access.profile &&
    actual.version === access.version
  );
}

export class SettingsAiProviders extends LitElement {
  static override properties = { settings: { attribute: false } };
  declare settings: SectionContext | undefined;
  private readonly resource = new ResourceController<Providers>(this);
  private readonly modal = new ProviderModal();
  private readonly ids = `settings-ai-providers-${++nextId}`;
  private editor: ProviderEditor | undefined;
  private session: Session | undefined;
  private refusedSession: Session | undefined;
  private observedRuntime: BrowserRuntime | undefined;
  private available: boolean | undefined;

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    this.observe();
    this.available = undefined;
    this.modal.close(false, this);
    super.disconnectedCallback();
  }

  protected override willUpdate() {
    if (!this.isConnected) return;
    const settings = this.settings;
    this.reportAvailability(settings);
    if (!settings?.invoiceAi) {
      this.observe();
      return;
    }
    const runtime = settingsRuntime(this);
    this.observe(runtime);
    this.syncEditor(settings.session, runtime);
  }

  private reportAvailability(settings: SectionContext | undefined) {
    if (!settings || this.available === settings.invoiceAi) return;
    this.available = settings.invoiceAi;
    settings.reportAvailable(this.available);
  }

  private observe(runtime?: BrowserRuntime) {
    if (runtime === this.observedRuntime) return;
    this.clearEditor();
    this.observedRuntime = runtime;
    this.resource.use(runtime, runtime && aiProviders);
  }

  private syncEditor(expected: Session, runtime: BrowserRuntime) {
    const session = runtime.session;
    if (!session || !sameProfile(expected, session) || this.denied()) return this.clearEditor();
    if (this.session === session) return;
    this.clearEditor();
    this.session = session;
    this.editor = new ProviderEditor(providerApi(runtime), {
      update: () => this.requestUpdate(),
      current: () => this.editorCurrent(session),
      signIn: () => {
        this.refusedSession = session;
        this.requestUpdate();
        this.signIn();
      },
    });
  }

  private editorCurrent(session: Session) {
    return this.isConnected && this.session === session && this.observedRuntime?.session === session;
  }

  protected override updated() {
    this.modal.sync(this, this.settings?.visible === true);
  }

  protected override render() {
    if (!this.settings?.invoiceAi) return nothing;
    return html`<section id="ai-providers" tabindex="-1"
      class="settings-card settings-page-card ai-settings" aria-label="AI providers">
      <header class="section-head">
        <div class="settings-heading-row settings-page-heading-row">
          <h2>AI providers</h2>
          <span class="settings-scope settings-page-scope">Your profile</span>
        </div>
        <p>Private to your profile · only you use these. A shared local service is marked.</p>
        ${learnMore(settingsHelp["ai-providers"])}
      </header>
      ${this.content()}
    </section>`;
  }

  private denied() {
    const value = this.resource.value;
    return (
      value?.status === "signed-out" || (value?.status === "failed" && accessLost(value.error)) || this.sessionRefused()
    );
  }

  private sessionRefused() {
    return this.refusedSession !== undefined && this.refusedSession === this.observedRuntime?.session;
  }

  private content() {
    const value = this.resource.value;
    if (this.denied()) return this.signedOut();
    if (value?.status === "ready") return this.roster(value.data);
    if (value?.status === "failed") return this.failedRead(value.data);
    if (value?.status === "not-installed") return this.failed(false);
    return loading();
  }

  private failedRead(data: Providers | undefined) {
    const stale = { message: "Could not read the AI providers. This list may be out of date.", code: "list_stale" };
    return data ? this.roster(data, stale) : this.failed(true);
  }

  private roster(data: Providers, stale?: Problem) {
    return this.editor ? this.editorContent(this.editor, data, stale) : loading();
  }

  private editorContent(editor: ProviderEditor, data: Providers, stale: Problem | undefined) {
    const { view } = editor;
    const admin = this.settings?.session.access.role === "admin";
    const old = view.at !== "list" ? banner(stale) : nothing;
    switch (view.at) {
      case "choose":
        return html`${old}${chooseKind(editor, data.providers)}`;
      case "form":
        return html`${old}${connectForm(editor, view, admin, `${this.ids}-key-hint`)}`;
      case "confirm":
        return html`${old}${confirmHost(editor, view, admin)}`;
      case "provider":
        return html`${old}${providerDetails(view, editor, admin, this.ids)}`;
      case "chatgpt":
        return html`${old}${chatgpt(editor, view.flow)}`;
      case "list":
        return providerList(data, editor, editor.listProblem ?? stale);
      default: {
        const exhaustive: never = view;
        return exhaustive;
      }
    }
  }

  private failed(retry: boolean) {
    return html`<div class="ai-panel settings-page-ai-panel">
      ${banner({ message: readFailed, code: "read_failed" })}
      ${retry ? html`<button type="button" class="secondary" @click=${() => this.resource.retry()}>Retry</button>` : nothing}
    </div>`;
  }

  private signedOut() {
    return html`<div class="ai-panel settings-page-ai-panel">
      ${this.sessionRefused() ? banner({ code: "signed_out", message: "Sign in again to continue." }) : nothing}
      <p class="settings-page-ai-copy">Sign in with your profile to connect your AI providers.</p>
      ${
        this.settings?.ingressPath
          ? nothing
          : html`<div class="actions settings-page-ai-actions">
        <button type="button" class="secondary" @click=${() => this.signIn()}>Sign in</button>
      </div>`
      }
    </div>`;
  }

  private signIn() {
    const settings = this.settings;
    if (!settings || settings.ingressPath) return;
    // Keep the Settings destination, never the parent's unscrubbed callback query.
    const { returnUrl } = settings;
    const next = returnUrl.hash === "#ai-providers" ? "/settings#ai-providers" : "/settings";
    settings.navigate(`/login?next=${encodeURIComponent(next)}`);
  }

  private clearEditor() {
    const editor = this.editor;
    this.session = undefined;
    this.editor = undefined;
    editor?.dispose();
  }
}

function loading() {
  return html`<p class="quiet" role="status">Loading AI providers…</p>`;
}

customElements.define("settings-ai-providers", SettingsAiProviders);
