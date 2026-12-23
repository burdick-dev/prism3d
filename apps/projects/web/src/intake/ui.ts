import type { ReadValue } from "@prism3d/shared/runtime";
import { html, nothing } from "lit";
import { live } from "lit/directives/live.js";

let nextId = 0;
export function intakeId(part: string) {
  return `projects-intake-${part}-${++nextId}`;
}

/** Same-owner intake presentations are placed by three independently styled tags. */
export function intakeClass(part: string) {
  return `projects-import-project-${part} projects-discover-${part} projects-project-detail-${part}`;
}

interface ButtonOptions {
  readonly secondary?: boolean;
  readonly disabled?: boolean | undefined;
  readonly label?: string | undefined;
  readonly type?: "button" | "submit";
}

export function button(label: string, click?: (event: MouseEvent) => void, options: ButtonOptions = {}) {
  return html`<button type=${options.type ?? "button"} class=${options.secondary ? intakeClass("secondary") : intakeClass("button")}
    ?disabled=${options.disabled} aria-label=${options.label ?? nothing} @click=${click}>${label}</button>`;
}

export function alert(code: string, message: string) {
  return html`<p class="banner" role="alert" data-error=${code}>${message}</p>`;
}

export function preventSubmit(event: Event) {
  event.preventDefault();
}

interface TextOptions {
  readonly type?: "text" | "url";
  readonly hint?: string | undefined;
  readonly placeholder?: string | undefined;
  readonly invalid?: boolean;
  readonly required?: boolean;
  readonly disabled?: boolean;
  readonly max?: number;
}

export function field(label: string, value: string, change: (value: string) => void, options: TextOptions = {}) {
  const { type = "text", hint, invalid, required, disabled, max, placeholder } = options;
  return html`<label class=${intakeClass("field")}>
    <span>${label}</span>
    <input class=${intakeClass("input")} aria-label=${label} type=${type} .value=${live(value)} maxlength=${max ?? nothing}
      ?required=${required} ?disabled=${disabled} aria-invalid=${invalid ? "true" : nothing} placeholder=${placeholder ?? nothing}
      @input=${(event: Event) => {
        if (event.currentTarget instanceof HTMLInputElement) change(event.currentTarget.value);
      }} />
    ${hint ? html`<small class=${intakeClass("hint")}>${hint}</small>` : nothing}
  </label>`;
}

export interface Option {
  readonly id: string;
  readonly label: string;
  readonly disabled?: boolean;
}

export function select(
  label: string,
  value: string,
  change: (value: string) => void,
  options: readonly Option[],
  disabled = false,
) {
  return html`<label class=${intakeClass("field")}>
    <span>${label}</span>
    <select class=${intakeClass("input")} aria-label=${label} ?disabled=${disabled}
      @change=${(event: Event) => {
        if (event.currentTarget instanceof HTMLSelectElement) change(event.currentTarget.value);
      }}>
      ${options.map(
        (option) => html`<option value=${option.id} ?disabled=${option.disabled}
        .selected=${live(option.id === value)}>${option.label}</option>`,
      )}
    </select>
  </label>`;
}

export function readFeedback(read: ReadValue<unknown> | undefined, loading: string, failed: string, retry: () => void) {
  if (!read || read.status === "loading") return html`<p role="status">${loading}</p>`;
  if (read.status === "ready") return nothing;
  return html`${alert(read.status === "failed" ? "load_failed" : read.status, failed)}
    ${button("Try again", retry, { secondary: true })}`;
}
