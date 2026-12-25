import { html, nothing } from "lit";
import { learnMore } from "../../../../../shared/web/src/help/controls";
import { settingsHelp } from "../../manifest.json";

export function cardHelp(bookmark: keyof typeof settingsHelp, label?: string) {
  return learnMore(settingsHelp[bookmark], label);
}

type ButtonOptions = {
  variant?: "primary" | "secondary" | "link" | "danger" | "link danger";
  disabled?: boolean;
  type?: "button" | "submit";
  label?: string;
};

export function button(label: string, action?: (event: MouseEvent) => void, options: ButtonOptions = {}) {
  return html`<button type=${options.type ?? "button"} class="projects-settings-button ${options.variant ?? "primary"}"
    aria-label=${options.label ?? nothing} ?disabled=${options.disabled} @click=${action}>${label}</button>`;
}

export function banner(code: string, message: string) {
  return html`<p class="banner" role="alert" data-error=${code}>${message}</p>`;
}

export function scopeBadge(scope: string) {
  return html`<span class="settings-page-scope">${scope}</span>`;
}

type FieldOptions = {
  type?: "text" | "password" | "url" | "number";
  required?: boolean;
  disabled?: boolean;
  readOnly?: boolean;
  hint?: string;
  autocomplete?: string;
  placeholder?: string;
  invalid?: boolean;
};

export function field(label: string, value: string, onInput: (value: string) => void, options: FieldOptions = {}) {
  return html`<label class="projects-settings-field">
    <span>${label}</span>
    <input class="projects-settings-input" aria-label=${label} type=${options.type ?? "text"} .value=${value}
      ?required=${options.required} ?disabled=${options.disabled} ?readonly=${options.readOnly}
      aria-invalid=${options.invalid ? "true" : nothing}
      autocomplete=${options.autocomplete ?? nothing} placeholder=${options.placeholder ?? nothing}
      @input=${(event: Event) => onInput((event.currentTarget as HTMLInputElement).value)} />
    ${options.hint ? html`<small class="projects-settings-hint">${options.hint}</small>` : ""}
  </label>`;
}

let nextId = 0;

export function settingsId(purpose: string) {
  return `projects-${purpose}-${++nextId}`;
}
