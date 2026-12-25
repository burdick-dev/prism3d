import { html, LitElement, nothing } from "lit";
import { learnMore } from "../../../../../../shared/web/src/help/controls";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { settingsHelp } from "../../../manifest.json";
import { settingsRuntime } from "../../settings-runtime";

export function contributes({ installed }: Pick<SectionContext, "installed">, owner: string, tag: string) {
  return installed.some(({ id, settingsSections }) => id === owner && settingsSections.includes(tag));
}

export function placement(context: SectionContext, owner: string, tag: string, preload = false) {
  if (!contributes(context, owner, tag)) return nothing;
  return html`<settings-placement .owner=${owner} .tag=${tag} .settings=${context} .preload=${preload}></settings-placement>`;
}

/**
 * A visit connects an installed owner only when its pane is opened. Hiding
 * the pane afterwards leaves the owner's element (and its draft) in place.
 */
class SettingsPlacement extends LitElement {
  static override properties = {
    owner: { attribute: false },
    tag: { attribute: false },
    settings: { attribute: false },
    preload: { attribute: false },
  };

  declare owner: string | undefined;
  declare tag: string | undefined;
  declare settings: SectionContext | undefined;
  declare preload: boolean | undefined;
  private state: "idle" | "loading" | "failed" | HTMLElement = "idle";
  private generation = 0;

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    this.generation += 1;
    if (this.state === "loading") this.state = "idle";
    super.disconnectedCallback();
  }

  override connectedCallback() {
    super.connectedCallback();
    this.requestUpdate();
  }

  protected override willUpdate(previous: ReadonlyMap<PropertyKey, unknown>) {
    if (previous.has("tag") || previous.has("owner")) {
      this.generation += 1;
      this.state = "idle";
    }
    if (this.state instanceof HTMLElement) return this.configure(this.state);
    if (this.state === "idle") this.loadIfNeeded();
  }

  private loadIfNeeded() {
    const { settings, owner, tag } = this;
    if (!settings || !owner || !tag || !(settings.visible || this.preload)) return;
    this.state = "loading";
    void this.place(owner, tag, this.generation);
  }

  protected override render() {
    const { state } = this;
    if (state === "idle") return nothing;
    if (state === "loading") return html`<p role="status">Loading settings…</p>`;
    if (state === "failed") {
      return html`<p role="alert">These settings could not load. Reload the page to try again.</p>`;
    }
    return state;
  }

  private async place(owner: string, tag: string, generation: number) {
    try {
      const node = await settingsRuntime(this).place(owner, tag);
      if (generation !== this.generation || !this.isConnected) return;
      this.configure(node);
      this.state = node;
    } catch {
      if (generation !== this.generation || !this.isConnected) return;
      this.state = "failed";
    }
    this.requestUpdate();
  }

  private configure(node: HTMLElement) {
    Object.assign(node, { settings: this.settings, readWhileHidden: this.preload === true });
  }
}

customElements.define("settings-placement", SettingsPlacement);

export function hasAccounts(context: SectionContext) {
  return (
    contributes(context, "printers", "printers-connected-account") ||
    contributes(context, "projects", "projects-connected-account")
  );
}

export class SettingsAccounts extends LitElement {
  static override properties = { settings: { attribute: false }, preloadCommunity: { attribute: false } };
  declare settings: SectionContext | undefined;
  declare preloadCommunity: boolean | undefined;

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const context = this.settings;
    if (!context) return nothing;
    return html`
      <section id="connected-accounts" tabindex="-1"
        class="settings-card settings-page-card connection-list" aria-labelledby="settings-connected-accounts-title">
        <header class="settings-page-card-head">
          <div class="settings-page-heading-row">
            <h2 id="settings-connected-accounts-title" class="settings-page-card-title">Connected accounts</h2>
            <span class="settings-page-scope">Your profile</span>
          </div>
          <p>Only you can see and use these connections.</p>
          ${learnMore(settingsHelp["connected-accounts"])}
        </header>
        ${placement({ ...context, reportAvailable: () => {} }, "printers", "printers-connected-account")}
        ${placement(context, "projects", "projects-connected-account", this.preloadCommunity)}
        ${
          contributes(context, "projects", "projects-connected-account")
            ? html`<p class="quiet">Public search and manual imports work without an account.</p>`
            : nothing
        }
      </section>
    `;
  }
}

customElements.define("settings-connected-accounts", SettingsAccounts);
