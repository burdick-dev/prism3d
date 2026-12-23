import { html, nothing } from "lit";
import { kindLabel, type Problem, type Provider } from "./responses";

export function audience(shared: boolean) {
  return shared ? "Shared local service · everyone in the workshop can use it" : "Your profile · only you can use it";
}

export function providerName(provider: Provider) {
  const label = kindLabel[provider.kind];
  return provider.address ? `${label} · ${provider.address}` : label;
}

/** A hidden Settings pane keeps its dialog draft without leaving a modal on the top layer. */
export class ProviderModal {
  private dialog: HTMLDialogElement | undefined;
  private opener: HTMLElement | undefined;

  sync(host: HTMLElement, visible: boolean) {
    const current = host.querySelector<HTMLDialogElement>("dialog.settings-page-ai-dialog") ?? undefined;
    if (current !== this.dialog) {
      this.close(visible, host);
      this.dialog = current;
      this.opener = undefined;
    }
    if (!current) return;
    if (!visible) {
      this.close(false, host);
      return;
    }
    if (current.open) return;
    const active = host.ownerDocument.activeElement;
    if (!this.opener && active instanceof HTMLElement && host.contains(active)) this.opener = active;
    current.showModal();
    current.querySelector<HTMLElement>("[autofocus], [data-ai-focus]")?.focus();
  }

  close(restore: boolean, host: HTMLElement) {
    if (!this.dialog?.open) return;
    this.dialog.close();
    if (!restore) return;
    const target = this.opener?.isConnected ? this.opener : host.querySelector<HTMLElement>("#ai-providers");
    target?.focus();
  }
}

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
