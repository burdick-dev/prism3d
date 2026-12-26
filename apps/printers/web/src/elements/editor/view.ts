import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing, type TemplateResult } from "lit";
import { live } from "lit/directives/live.js";

export type Problem = { code: string; message: string };

export function answer<T>(value: ReadValue<T> | undefined) {
  return value?.status === "ready" || value?.status === "failed" ? value.data : undefined;
}

export function banner(problem?: Problem) {
  return problem
    ? html`<p class="printers-editor-banner" role="alert" data-error=${problem.code}>${problem.message}</p>`
    : nothing;
}

export function heading(title: string, detail: string, action: typeof nothing | TemplateResult = nothing) {
  return html`<header class="printers-editor-heading">
    <div><h1 class="printers-editor-title">${title}</h1><p class="printers-editor-hint">${detail}</p></div>
    ${action}
  </header>`;
}

type Field = {
  label: string;
  name: string;
  initial?: string | undefined;
  value?: string | undefined;
  hint?: string | undefined;
  placeholder?: string | undefined;
  required?: boolean | undefined;
  secret?: boolean;
  autocomplete?: "off";
  inputmode?: "url";
  maxlength?: number;
  invalid?: boolean | undefined;
  input?: ((input: HTMLInputElement) => void) | undefined;
};

export function field(id: string, options: Field) {
  const { label, name, value, initial, hint, placeholder, required, secret, maxlength, invalid, input } = options;
  const hintId = `${id}-${name}-hint`;
  return html`<div class="printers-editor-field">
    <label for=${`${id}-${name}`}>${label}</label>
    <input class="printers-editor-input" id=${`${id}-${name}`} name=${name} type=${secret ? "password" : "text"}
      .value=${value === undefined ? (initial ?? "") : live(value)} ?required=${required}
      maxlength=${maxlength ?? nothing} placeholder=${placeholder ?? nothing}
      autocomplete=${secret ? "off" : (options.autocomplete ?? nothing)}
      inputmode=${options.inputmode ?? nothing} spellcheck=${options.inputmode === "url" || secret ? "false" : nothing}
      aria-describedby=${hint ? hintId : nothing} aria-invalid=${invalid ? "true" : nothing}
      @input=${(event: Event) => {
        if (event.currentTarget instanceof HTMLInputElement) input?.(event.currentTarget);
      }}>
    ${hint ? html`<span class="printers-editor-hint" id=${hintId}>${hint}</span>` : nothing}
  </div>`;
}

export function formOf(event: Event) {
  event.preventDefault();
  return event.currentTarget instanceof HTMLFormElement ? event.currentTarget : undefined;
}

export function inputValue(event: Event) {
  const target = event.currentTarget;
  return target instanceof HTMLInputElement || target instanceof HTMLSelectElement ? target.value : "";
}

export function checked(event: Event) {
  return event.currentTarget instanceof HTMLInputElement && event.currentTarget.checked;
}

export function button(
  label: string,
  action: (event: MouseEvent) => void,
  disabled = false,
  style: "primary" | "secondary" | "link" | "danger-link" = "secondary",
) {
  const variant = style === "link" ? "text" : style;
  return html`<button type="button" data-action=${variant === "danger-link" ? nothing : variant}
    class=${variant === "danger-link" ? "printers-editor-button pe-danger-link" : nothing}
    ?disabled=${disabled} @click=${action}>${label}</button>`;
}
