import { html, nothing } from "lit";

const names = ["File", "Filaments", "Places", "Check and import"];

export function steps(step: number, narrow: boolean) {
  if (narrow) return html`<p class="quiet" aria-current="step">${step} of ${names.length} · ${names[step - 1]}</p>`;
  return html`
    <ol class="filament-import-steps" aria-label="Steps">
      ${names.map((name, index) => {
        const number = index + 1;
        const status = number < step ? "done" : number === step ? "current" : "later";
        return html`
          <li class="filament-import-step" data-status=${status} aria-current=${status === "current" ? "step" : nothing}>
            <span class="filament-import-step-dot" data-status=${status} aria-hidden="true">${
              status === "done" ? "✓" : number
            }</span>
            ${name}
          </li>`;
      })}
    </ol>`;
}
