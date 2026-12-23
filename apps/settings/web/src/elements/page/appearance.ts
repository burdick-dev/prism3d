import { html, LitElement } from "lit";
import { readAppearance, saveAppearance } from "../../../../../../shared/web/src/appearance";

const choices = [
  {
    label: "Light",
    value: "light",
    icon: "M8 1v2m0 10v2M1 8h2m10 0h2M3 3l1.4 1.4m7.2 7.2L13 13M3 13l1.4-1.4m7.2-7.2L13 3M11 8a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z",
  },
  { label: "Dark", value: "dark", icon: "M14 9.4A6 6 0 0 1 6.6 2 6 6 0 1 0 14 9.4Z" },
  { label: "System", value: "system", icon: "M2 2.5h12v8.5H2zM8 11v2.5m-3 0h6" },
] as const;
let nextPickerId = 0;

class SettingsAppearance extends LitElement {
  private readonly headingId = `settings-appearance-${++nextPickerId}`;

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const theme = `${this.headingId}-theme`;
    const help = `${this.headingId}-help`;
    return html`
      <section class="settings-card settings-page-card appearance-settings" aria-labelledby=${this.headingId}>
        <header class="settings-page-card-head">
          <div class="settings-page-heading-row">
            <h2 id=${this.headingId} class="settings-page-card-title">Appearance</h2>
            <span class="settings-page-scope">This browser</span>
          </div>
        </header>
        <div class="settings-page-appearance">
          <p class="settings-page-sr-only" id=${theme}>Theme</p>
          <div role="radiogroup" aria-labelledby=${theme} aria-describedby=${help} class="settings-page-appearance-picker">
            ${choices.map(({ label, value, icon }) => this.option(theme, label, value, icon))}
          </div>
          <p class="settings-page-appearance-help" id=${help}>
            System follows your device. This choice is saved in this browser.
          </p>
        </div>
      </section>
    `;
  }

  private option(theme: string, label: string, value: string, icon: string) {
    const selected = readAppearance() === value;
    return html`
      <label class="settings-page-appearance-option">
        <input class="settings-page-appearance-radio" type="radio" name=${theme}
          .checked=${selected} @change=${() => this.choose(value)} />
        <span class="settings-page-appearance-label" ?data-selected=${selected}>
          <svg class="settings-page-appearance-icon" viewBox="0 0 16 16" aria-hidden="true"><path d=${icon}></path></svg>
          ${label}
        </span>
      </label>
    `;
  }

  private choose(value: string) {
    saveAppearance(value);
    this.requestUpdate();
  }
}

customElements.define("settings-appearance", SettingsAppearance);
