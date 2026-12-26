import { html, LitElement, nothing } from "lit";
import { readAppearance, saveAppearance } from "../../../../../../shared/web/src/appearance";
import { learnMore, settingHelp } from "../../../../../../shared/web/src/help/controls";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { settingsHelp } from "../../../manifest.json";
import { type Category, categories, categoryHref } from "./address";
import "../../sections/ai-providers/section";
import "../../sections/home-assistant/section";
import "../../sections/network/network";
import "../../sections/network/network.css";
import "../../sections/people/people";
import "../../sections/people/people.css";
import "../../sections/release-updates/section";
import "../../sections/release-updates/release-updates.css";
import "../../sections/sign-in/sign-in";
import "../../sections/sign-in/sign-in.css";

export function general(context: SectionContext, privateAccounts: HTMLElement | undefined) {
  const ingress = Boolean(context.ingressPath);
  const admin = context.session.access.role === "admin";
  const localAdmin = !ingress && admin;
  return html`
    <div class="settings-page-columns">
      ${identity(context, ingress, localAdmin)}
      ${integrations(context, admin || ingress)}
      ${privateAccounts ?? nothing}
      ${network(context, localAdmin)}
      <settings-release-updates .settings=${context}></settings-release-updates>
    </div>
    ${roleNote(context, ingress || admin)}
  `;
}

function identity(context: SectionContext, ingress: boolean, localAdmin: boolean) {
  return html`
    ${localAdmin ? html`<settings-sign-in .settings=${context}></settings-sign-in>` : nothing}
    <settings-appearance></settings-appearance>
    ${ingress ? nothing : html`<settings-people .settings=${context}></settings-people>`}
  `;
}

function integrations(context: SectionContext, showClimate: boolean) {
  return html`
    ${
      context.climate && showClimate
        ? html`<settings-home-assistant .settings=${context}></settings-home-assistant>`
        : nothing
    }
    ${context.invoiceAi ? html`<settings-ai-providers .settings=${context}></settings-ai-providers>` : nothing}
  `;
}

function network(context: SectionContext, localAdmin: boolean) {
  const filament = context.installed.some(({ id }) => id === "filament");
  return localAdmin && filament ? html`<settings-network .settings=${context}></settings-network>` : nothing;
}

function roleNote(context: SectionContext, managesSignIn: boolean) {
  if (!context.standaloneFilament || managesSignIn) return nothing;
  return html`<p class="quiet">
    Sign-in, people and network are set up by a Filament Admin. Your own devices and recovery codes are yours to
    manage here.
  </p>`;
}

export function categoryUnavailable(label: string | undefined) {
  return label
    ? html`<p class="settings-page-unavailable" role="status">${label} settings are not available here.</p>`
    : nothing;
}

export function settingsHeader(ingressPath: string, active: Category, visible: ReadonlySet<Category>) {
  return html`
    <header class="heading settings-page-header">
      <div><h1 class="settings-page-title">Settings</h1></div>
      ${
        ingressPath
          ? nothing
          : html`<form action="/logout" method="post">
              <button type="submit" class="secondary">Sign out</button>
            </form>`
      }
    </header>
    <nav class="settings-page-categories" aria-label="Settings categories">
      ${categories.map(({ id, label }) =>
        visible.has(id)
          ? html`<a class="settings-page-category" href=${categoryHref(ingressPath, id)}
              aria-current=${active === id ? "page" : nothing}>${label}</a>`
          : nothing,
      )}
    </nav>
  `;
}

const themes = [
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
      <section class="settings-card settings-page-card appearance-settings" id="appearance" tabindex="-1" aria-labelledby=${this.headingId}>
        <header class="settings-page-card-head">
          <div class="settings-page-heading-row">
            <h2 id=${this.headingId} class="settings-page-card-title">Appearance</h2>
            <span class="settings-page-scope">This browser</span>
          </div>
          ${learnMore(settingsHelp.appearance)}
        </header>
        <div class="settings-page-appearance">
          <p class="settings-page-sr-only" id=${theme}>Theme</p>
          <div role="radiogroup" aria-labelledby=${theme} aria-describedby=${help} class="settings-page-appearance-picker">
            ${themes.map(({ label, value, icon }) => this.option(theme, label, value, icon))}
          </div>
          <div class="settings-page-appearance-help">
            <p id=${help}>System follows your device. This choice is saved in this browser.</p>
            ${settingHelp("Theme", "Choose a light or dark theme, or follow this device’s setting. Only this browser changes.", settingsHelp.theme)}
          </div>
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
