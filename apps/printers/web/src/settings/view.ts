import { type ReadValue, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type ReactiveController } from "lit";
import { type SectionContext, settingsHref } from "../../../../../shared/web/src/settings";

export const printers = { id: "printers" };
export const host = { id: "host" };

export function settingsHeading(title: string, scope?: "Your profile" | "Workshop", id?: string, help?: string) {
  return html`<header class="section-head settings-page-card-head">
    <div class="settings-heading-row settings-page-heading-row">
      <h2 id=${id ?? nothing} class="settings-page-card-title">${title}</h2>
      ${scope ? html`<span class="settings-scope settings-page-scope">${scope}</span>` : nothing}
    </div>
    ${help ? html`<p>${help}</p>` : nothing}
  </header>`;
}

export function banner(message: string, code?: string) {
  return html`<p class="banner" role="alert" data-error=${code ?? nothing}>${message}</p>`;
}

export function answer<T>(value: ReadValue<T> | undefined) {
  return value?.status === "ready" || value?.status === "failed" ? value.data : undefined;
}

export function available<T>(value: ReadValue<T | null> | undefined) {
  return value?.status !== "signed-out" && value?.status !== "not-installed" && answer(value) !== null;
}

let sequence = 0;

export abstract class SettingsElement extends LitElement {
  static override properties = { settings: { attribute: false } };
  declare settings: SectionContext | undefined;
  protected readonly uid = `printers-settings-${++sequence}`;

  protected override createRenderRoot() {
    return this;
  }

  protected get runtime() {
    return runtimeFor(this.ownerDocument);
  }

  protected get admin() {
    return this.settings?.session.access.role === "admin";
  }

  protected href(path: string) {
    return settingsHref(this.settings?.ingressPath ?? "", path);
  }

  protected signIn() {
    if (!this.settings || this.settings.ingressPath) return;
    const { pathname, search, hash } = this.ownerDocument.defaultView?.location ?? this.settings.returnUrl;
    this.ownerDocument.defaultView?.location.assign(
      `/login?${new URLSearchParams({ next: `${pathname}${search}${hash}` })}`,
    );
  }

  protected sessionChanged(previous: SectionContext | undefined) {
    return previous?.session !== this.settings?.session;
  }
}

/** Suspend a hidden category's modal without discarding its editor. */
export class SettingsModal implements ReactiveController {
  private dialog: HTMLDialogElement | undefined;
  private opener: HTMLElement | undefined;
  private focusKey: string | undefined;

  constructor(private readonly element: SettingsElement) {
    element.addController(this);
  }

  remember(opener: EventTarget | null) {
    if (opener instanceof HTMLElement) this.opener = opener;
  }

  hostUpdated() {
    const next = this.element.querySelector<HTMLDialogElement>("dialog.printers-settings-dialog") ?? undefined;
    const visible = this.element.settings?.visible && !this.element.hidden;
    if (this.dialog !== next || !visible) this.close(Boolean(visible));
    this.dialog = next;
    if (!next) {
      this.opener = undefined;
      return;
    }
    if (!visible) return;
    if (!next.open) next.showModal();
    const target = next.querySelector<HTMLElement>("[data-modal-focus]");
    const key = target?.dataset["modalFocus"];
    if (key !== this.focusKey) {
      this.focusKey = key;
      target?.focus();
    }
  }

  hostDisconnected() {
    this.close(false);
    this.opener = undefined;
  }

  private close(restore: boolean) {
    this.focusKey = undefined;
    if (!this.dialog?.open) return;
    this.dialog.close();
    if (!restore) return;
    this.opener?.focus();
    if (this.element.ownerDocument.activeElement !== this.opener) {
      this.element.querySelector<HTMLElement>("[data-modal-opener]")?.focus();
    }
  }
}
