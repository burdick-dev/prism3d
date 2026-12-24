import type { ReactiveController, ReactiveControllerHost } from "lit";

/** Until #109 supplies an app language, follow the browser's preferred language. */
export class CatalogLocale implements ReactiveController {
  private view: Window | null = null;
  private readonly change = () => this.host.requestUpdate();

  constructor(private readonly host: ReactiveControllerHost & HTMLElement) {
    host.addController(this);
  }

  get value(): string {
    return this.host.ownerDocument.defaultView?.navigator.language || "en";
  }

  hostConnected() {
    this.view = this.host.ownerDocument.defaultView;
    this.view?.addEventListener("languagechange", this.change);
    this.host.requestUpdate();
  }

  hostDisconnected() {
    this.view?.removeEventListener("languagechange", this.change);
    this.view = null;
  }
}

/** Only presentation uses this name; the canonical color record stays intact. */
export function displayColorName(original: string, localized: unknown): string {
  return typeof localized === "string" && localized.trim() ? localized : original;
}
