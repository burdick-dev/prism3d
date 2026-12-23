import { html, nothing, type TemplateResult } from "lit";

export function choices<T extends string>(entries: Record<T, string>) {
  return Object.entries(entries).map(([id, label]) => html`<option value=${id}>${label}</option>`);
}

export function numberChoices(values: readonly number[], label: (n: number) => string | number) {
  return values.map((n) => html`<option value=${n}>${label(n)}</option>`);
}

export function settingSelect(
  label: string,
  current: string | number,
  options: TemplateResult[],
  change: (value: string) => void,
  disabled: boolean,
  hint?: string,
) {
  return html`<label class="printers-settings-row">${label}<select class="printers-settings-select"
    aria-describedby=${hint ?? nothing}
    data-current=${current}
    ?disabled=${disabled}
    @change=${(e: Event) => {
      if (e.currentTarget instanceof HTMLSelectElement) change(e.currentTarget.value);
    }}
  >${options}</select></label>`;
}

export function syncSelects(root: HTMLElement) {
  // Set controlled selections after the options exist, including newly revealed controls.
  for (const select of root.querySelectorAll<HTMLSelectElement>("select[data-current]")) {
    const value = select.dataset["current"];
    if (value !== undefined && select.value !== value) select.value = value;
  }
}
