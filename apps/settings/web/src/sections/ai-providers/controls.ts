import { html, nothing } from "lit";
import type { Problem } from "./provider-data";

export function banner(problem: Problem | undefined) {
  return problem
    ? html`<p class="banner settings-page-ai-banner" role="alert" data-error=${problem.code ?? nothing}>${problem.message}</p>`
    : nothing;
}

type Field = {
  label: string;
  value: string;
  edit: (value: string) => void;
  type?: "password" | "url";
  placeholder?: string;
  hint?: string | undefined;
  hintId?: string;
};

export function field({ label, value, edit, type, placeholder, hint, hintId }: Field) {
  const describedBy = hint && hintId ? hintId : nothing;
  return html`<div class="field settings-page-ai-field">
    <label class="settings-page-ai-label">
      ${label}
      <input
        class="settings-page-ai-input"
        type=${type ?? "text"}
        autocomplete=${type === "password" ? "new-password" : "off"}
        spellcheck="false"
        placeholder=${placeholder ?? nothing}
        aria-describedby=${describedBy}
        .value=${value}
        @input=${(event: Event) => {
          if (event.currentTarget instanceof HTMLInputElement) edit(event.currentTarget.value);
        }}
      />
    </label>
    ${hint ? html`<span id=${describedBy} class="hint settings-page-ai-hint">${hint}</span>` : nothing}
  </div>`;
}
