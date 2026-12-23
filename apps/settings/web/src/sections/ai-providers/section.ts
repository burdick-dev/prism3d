import { ResourceController, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { settingsRuntime } from "../../settings-runtime";
import { providerApi } from "./api";
import { chatgpt } from "./chatgpt";
import { chooseKind, confirmHost, connectForm } from "./connect";
import { banner } from "./controls";
import { ProviderEditor } from "./editor";
import { ProviderModal } from "./modal";
import type { Problem, Providers } from "./provider-data";
import { providerDetails, providerList } from "./providers";
import { accessLost, aiProviders, readFailed } from "./responses";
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
  private bound = false;
  private available: boolean | undefined;

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    this.clearEditor();
    this.resource.use(undefined, undefined);
    this.bound = false;
    this.available = undefined;
    this.modal.close(false, this);
    super.disconnectedCallback();
  }

  protected override willUpdate() {
    if (!this.isConnected) return;
    const settings = this.settings;
    const enabled = settings?.invoiceAi === true;
    if (settings && this.available !== enabled) {
      this.available = enabled;
      settings.reportAvailable(enabled);
    }
    if (enabled !== this.bound) {
      this.bound = enabled;
      this.resource.use(enabled ? settingsRuntime(this) : undefined, enabled ? aiProviders : undefined);
    }
    if (!enabled || !settings) return this.clearEditor();

    const runtime = settingsRuntime(this);
    const session = runtime.session;
    if (!session || !sameProfile(settings.session, session) || this.denied()) return this.clearEditor();
    if (this.session === session) return;
    this.clearEditor();
    this.session = session;
    this.editor = new ProviderEditor(providerApi(runtime), {
      update: () => this.requestUpdate(),
      current: () => this.isConnected && this.session === session && runtime.session === session,
      signIn: () => {
        this.refusedSession = session;
        this.requestUpdate();
        this.signIn();
      },
    });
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
      </header>
      ${this.content()}
    </section>`;
  }

  private denied() {
    const value = this.resource.value;
    return (
      value?.status === "signed-out" ||
      (value?.status === "failed" && accessLost(value.error)) ||
      (this.refusedSession !== undefined && this.refusedSession === settingsRuntime(this).session)
    );
  }

  private content() {
    const value = this.resource.value;
    const editor = this.editor;
    if (this.denied()) return this.signedOut();
    if (value?.status === "not-installed") return this.failed(false);
    if (value?.status === "failed" && !value.data) return this.failed(true);
    if (!editor || !value || (value.status !== "ready" && value.status !== "failed") || !value.data) {
      return html`<p class="quiet" role="status">Loading AI providers…</p>`;
    }
    const stale =
      value.status === "failed"
        ? { message: "Could not read the AI providers. This list may be out of date.", code: "list_stale" }
        : undefined;
    return this.editorContent(editor, value.data, stale);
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
      ${
        this.refusedSession === settingsRuntime(this).session
          ? banner({ code: "signed_out", message: "Sign in again to continue." })
          : nothing
      }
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

customElements.define("settings-ai-providers", SettingsAiProviders);
