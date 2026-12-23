import { html, type TemplateResult } from "lit";

export function option(value: string, label: string) {
  return html`<option value=${value}>${label}</option>`;
}

export function options(labels: Readonly<Record<string, string>>) {
  return Object.entries(labels).map(([value, label]) => option(value, label));
}

export function picker(
  label: string,
  choices: TemplateResult | readonly TemplateResult[],
  selected: string,
  disabled: boolean,
  change: (value: string) => void,
) {
  return html`<label class="projects-settings-revision-label">
    ${label}
    <select class="projects-settings-revision-input" data-projects-revision-value=${selected}
      ?disabled=${disabled} @change=${(event: Event) => {
        if (event.currentTarget instanceof HTMLSelectElement) change(event.currentTarget.value);
      }}>${choices}</select>
  </label>`;
}

export function syncPickers(form: Element | null) {
  // Apply selection after Lit has updated every option, including a freshly loaded project list.
  for (const select of form?.querySelectorAll<HTMLSelectElement>("select[data-projects-revision-value]") ?? []) {
    const selected = select.getAttribute("data-projects-revision-value");
    if (selected !== null && select.value !== selected) select.value = selected;
  }
}

export function alert(code: string, message: string | TemplateResult) {
  return html`<p class="projects-settings-revision-alert" role="alert" data-error=${code}>${message}</p>`;
}

export function status(state: string, message: string) {
  return html`<p class="projects-settings-revision-note" role="status" aria-label=${message} data-state=${state}>${message}</p>`;
}
