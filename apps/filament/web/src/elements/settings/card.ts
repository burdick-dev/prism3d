import {
  type BrowserRuntime,
  type ReadValue,
  type Resource,
  ResourceController,
  RuntimeError,
} from "@prism3d/shared/runtime";
import { html, type LitElement, nothing, type TemplateResult } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import { Refusal } from "../../settings/transport";

export type Content = string | TemplateResult | typeof nothing;

/** A card keeps only editor state. Admitted server data is read through the runtime. */
export abstract class Card {
  protected runtime: BrowserRuntime | undefined;
  protected context: SectionContext | undefined;
  protected busy = false;
  private generation = 0;

  constructor(protected readonly host: LitElement) {}

  configure(runtime: BrowserRuntime | undefined, context: SectionContext | undefined, replaced: boolean) {
    this.runtime = runtime;
    this.context = context;
    if (replaced) {
      this.generation++;
      this.busy = false;
      this.reset();
    }
    this.bind();
  }

  protected abstract bind(): void;
  protected abstract reset(): void;

  protected update() {
    this.host.requestUpdate();
  }

  protected async write<T>(
    work: (runtime: BrowserRuntime) => Promise<T>,
    done: (result: T) => void,
    failed: (error: unknown) => void,
  ) {
    const runtime = this.runtime;
    if (this.busy || !runtime || !this.context?.visible) return;
    const generation = this.generation;
    const current = () => this.host.isConnected && this.generation === generation;
    this.busy = true;
    this.update();
    try {
      const result = await work(runtime);
      if (current()) done(result);
    } catch (error) {
      if (current() && !(error instanceof RuntimeError)) failed(error);
    } finally {
      if (current()) {
        this.busy = false;
        this.update();
      }
    }
  }

  protected get loginHref() {
    const context = this.context;
    if (!context || context.ingressPath) return undefined;
    const { pathname, search, hash } = context.returnUrl;
    return `/login?next=${encodeURIComponent(`${pathname}${search}${hash}`)}`;
  }
}

/** Context changes on navigation, but only changed read inputs should rebind a query. */
export class CardRead<T> extends ResourceController<T> {
  private runtime: BrowserRuntime | undefined;

  constructor(
    host: LitElement,
    private readonly resource: Resource<T>,
  ) {
    super(host);
  }

  bind(runtime: BrowserRuntime | undefined) {
    if (runtime === this.runtime) return;
    this.runtime = runtime;
    this.use(runtime, this.resource);
  }
}

export function failure(value: ReadValue<unknown> | undefined) {
  return value?.status === "failed" ? value.error : undefined;
}

/** A transient failure keeps the last admitted data; an access refusal never does. */
export function data<T>(value: ReadValue<T> | undefined): T | undefined {
  if (value?.status === "ready") return value.data;
  if (value?.status !== "failed") return undefined;
  if (value.error instanceof Refusal && [401, 403, 404].includes(value.error.status)) return undefined;
  return value.data;
}

export function card(title: string, scope: string | null, body: Content, description?: string, label = title) {
  return html`<section class="settings-page-card filament-settings-card" aria-label=${label}>
    <header class="filament-settings-head">
      <div class="settings-page-heading-row filament-settings-heading">
        <h2 class="filament-settings-title">${title}</h2>
        ${scope ? html`<span class="settings-page-scope filament-settings-scope">${scope}</span>` : nothing}
      </div>
      ${description ? html`<p class="filament-settings-description">${description}</p>` : nothing}
    </header>
    ${body}
  </section>`;
}

export function alert(message: string | null | undefined) {
  return message ? html`<p class="filament-settings-alert" role="alert">${message}</p>` : nothing;
}

export function status(message: string) {
  return html`<p class="filament-settings-quiet" role="status">${message}</p>`;
}

export function actions(...buttons: Content[]) {
  return html`<div class="filament-settings-actions">${buttons}</div>`;
}

export function button(
  label: string,
  onClick: () => void,
  options: {
    secondary?: boolean;
    disabled?: boolean;
    name?: string;
  } = {},
) {
  return html`<button
    type="button"
    class=${options.secondary ? "filament-settings-secondary" : "filament-settings-primary"}
    aria-label=${options.name ?? nothing}
    ?disabled=${options.disabled ?? false}
    @click=${onClick}
  >${label}</button>`;
}

export function submit(label: string, disabled: boolean) {
  return html`<button type="submit" class="filament-settings-primary" ?disabled=${disabled}>${label}</button>`;
}

export function field(name: string, label: string, maxLength?: number) {
  return html`<label class="filament-settings-field">
    <span>${label}</span>
    <input class="filament-settings-input" name=${name} maxlength=${maxLength ?? nothing}
      autocomplete="off" spellcheck="false" />
  </label>`;
}

export function formData(event: SubmitEvent) {
  event.preventDefault();
  return event.currentTarget instanceof HTMLFormElement ? new FormData(event.currentTarget) : new FormData();
}

export function value(form: FormData, name: string) {
  return String(form.get(name) ?? "").trim();
}

export function row(name: string, detail: string, line: string, action: Content) {
  return html`<article class="filament-settings-row">
    <div>
      <p class="filament-settings-name">${name}</p>
      <p class="filament-settings-detail">${detail}</p>
      <p class="filament-settings-quiet">${line}</p>
    </div>
    ${action}
  </article>`;
}

export function copyable(label: string, value: string, said: (notice: string) => void) {
  async function copy() {
    try {
      await navigator.clipboard.writeText(value);
      said(`${label} copied.`);
    } catch {
      said(`Could not copy the ${label.toLowerCase()}. Select it and copy it instead.`);
    }
  }
  return html`<div class="filament-settings-copy">
    <div><p class="filament-settings-quiet">${label}</p><code class="filament-settings-code">${value}</code></div>
    ${button("Copy", () => void copy(), { secondary: true, name: `Copy ${label.toLowerCase()}` })}
  </div>`;
}
