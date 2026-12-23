import { html, LitElement, nothing } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { contributes, placement } from "./general";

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
