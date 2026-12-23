import { html, LitElement, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { settingsRuntime } from "../../settings-runtime";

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
