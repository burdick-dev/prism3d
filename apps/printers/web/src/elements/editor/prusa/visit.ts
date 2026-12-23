import type { BrowserRuntime, ReadValue } from "@prism3d/shared/runtime";
import type { EditorHost } from "../local";
import { type Accounts, accountsResource } from "./api";

/** Returning to the tab rechecks this profile; no private details survive the prior visit. */
export class AccountVisit {
  private read: ReturnType<BrowserRuntime["watch"]> | undefined;
  private pending: AbortController | undefined;

  constructor(
    private readonly host: EditorHost,
    private readonly reset: () => void,
    private readonly receive: (value: ReadValue<Accounts>) => void,
  ) {
    const win = host.document.defaultView;
    win?.addEventListener("focus", this.refresh);
    win?.addEventListener("pagehide", this.suspend);
    win?.addEventListener("pageshow", this.restored);
    host.document.addEventListener("visibilitychange", this.refresh);
  }

  get signal() {
    return this.pending?.signal;
  }

  refresh = () => {
    this.suspend();
    if (this.host.document.hidden || this.host.runtime.session?.access.role === "guest") return;
    this.pending = new AbortController();
    this.read = this.host.runtime.watch(accountsResource(), this.receive);
  };

  private restored = (event: PageTransitionEvent) => {
    if (event.persisted) this.refresh();
  };

  private suspend = () => {
    this.pending?.abort();
    this.read?.unsubscribe();
    this.pending = this.read = undefined;
    this.reset();
  };

  dispose() {
    this.suspend();
    const win = this.host.document.defaultView;
    win?.removeEventListener("focus", this.refresh);
    win?.removeEventListener("pagehide", this.suspend);
    win?.removeEventListener("pageshow", this.restored);
    this.host.document.removeEventListener("visibilitychange", this.refresh);
  }
}
