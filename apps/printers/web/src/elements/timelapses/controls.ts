import { html, nothing } from "lit";
import { seconds } from "./library";

export function heading(title: string, action?: unknown) {
  return html`<header class="printers-timelapses-heading"><h1 class="printers-timelapses-title">${title}</h1>${action}</header>`;
}

export function banner(message: string, code: string, action?: unknown) {
  return html`<p class="printers-timelapses-banner" role="alert" data-error=${code}>${message} ${action}</p>`;
}

export function incomplete() {
  return banner("Incomplete timelapse. Recording stopped at the capture limit.", "capture_limit");
}

const buttonClasses = {
  primary: "printers-timelapses-button",
  secondary: "printers-timelapses-button printers-timelapses-secondary",
  danger: "printers-timelapses-button printers-timelapses-danger",
  link: "link-chip",
  "danger-link": "link danger",
};

export function button(
  name: string,
  click: (event: Event) => void,
  options: { readonly disabled?: boolean; readonly kind?: keyof typeof buttonClasses } = {},
) {
  return html`<button type="button" class=${buttonClasses[options.kind ?? "primary"]}
    data-tl-action=${name} ?disabled=${options.disabled ?? false} @click=${click}>${name}</button>`;
}

export function option(value: string | number, label: string) {
  return html`<option value=${value}>${label}</option>`;
}

/** Apply controlled values after Lit has inserted the options, including a new native playback rate. */
export function syncSelects(root: HTMLElement) {
  for (const select of root.querySelectorAll<HTMLSelectElement>("select[data-tl-value]")) {
    const value = select.dataset["tlValue"];
    if (value !== undefined && select.value !== value) select.value = value;
  }
}

export function selectValue(event: Event) {
  return event.currentTarget instanceof HTMLSelectElement ? event.currentTarget.value : "";
}

export function speed(label: string, value: number, change: (value: number, event: Event) => void) {
  const rates = [0.5, 1, 1.5, 2, 4];
  // Native video controls can select additional rates.
  if (!rates.includes(value)) rates.push(value);
  return html`<label class="printers-timelapses-field">
    ${label}
    <select class="printers-timelapses-select printers-timelapses-speed" data-tl-value=${value}
      @change=${(event: Event) => change(Number(selectValue(event)), event)}>
      ${rates.map((rate) => option(rate, `${rate}×`))}
    </select>
  </label>`;
}

export function slider(label: string, max: number, value: number, change: (value: number) => void, invalid = false) {
  const volume = label === "Volume";
  const text = volume ? `${value}%` : seconds(value);
  return html`<label class="printers-timelapses-field printers-timelapses-slider">
    ${label} <strong aria-hidden="true">${text}</strong>
    <input aria-label=${label} aria-valuetext=${text} type="range" min="0" class="printers-timelapses-range"
      step=${volume ? 1 : 0.001} max=${max} ?disabled=${!max} .value=${String(value)}
      aria-invalid=${invalid ? "true" : nothing} @input=${(event: Event) => {
        if (event.currentTarget instanceof HTMLInputElement) change(event.currentTarget.valueAsNumber);
      }}>
  </label>`;
}
