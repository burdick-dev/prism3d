import { html, nothing, type TemplateResult } from "lit";
import { banner } from "../screen/ui";
import type { Editor } from "./editor";
import type { Design, DesignId, DesignWrite } from "./model";
import type { Screen } from "./navigation";

export interface Actions {
  readonly id: (key: string) => string;
  readonly show: (screen: Screen, focus?: string, verify?: boolean) => void;
  readonly render: () => void;
  readonly save: (change: DesignWrite, next?: (id: DesignId) => Screen, focus?: string) => void;
  readonly refresh: () => void;
}

export interface ItemView {
  readonly item: Design;
  readonly editor: Editor;
  readonly actions: Actions;
}

interface ButtonOptions {
  readonly id?: string;
  readonly disabled?: boolean;
  readonly tone?: "secondary" | "danger";
}

export function button(label: string, action: () => void, { id, disabled, tone }: ButtonOptions = {}) {
  return html`<button type="button" class="projects-my-designs-button ${tone ?? ""}" id=${id ?? nothing}
    ?disabled=${disabled} @click=${action}>${label}</button>`;
}

export function header(title: string) {
  return html`<header><h1 class="projects-my-designs-page-title">${title}</h1></header>`;
}

export function notice(content: string, code: string) {
  return html`<div class="projects-my-designs-notice">${banner(content, code)}</div>`;
}

export function guidance(title: string, text: string) {
  return html`<section class="projects-my-designs-panel">
    <p class="projects-my-designs-label">Good to know</p>
    <h2 class="projects-my-designs-heading">${title}</h2><p class="projects-my-designs-copy">${text}</p>
  </section>`;
}

export function panels(...parts: readonly TemplateResult[]) {
  return html`<div class="projects-my-designs-panels">${parts}</div>`;
}
