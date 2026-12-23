import { RuntimeError, runtimeFor } from "@prism3d/shared/runtime";
import type { ReactiveController, ReactiveControllerHost } from "lit";
import { SignedOut } from "../data/errors";
import type { Changed } from "../data/spool-changes";

/** Editors hold only draft/pending state. The runtime owns the write and its cache effects. */
export class Task implements ReactiveController {
  private attempt: object = {};
  busy = false;
  error: { message: string; code?: string } | null = null;

  constructor(private readonly host: ReactiveControllerHost & HTMLElement) {
    host.addController(this);
  }

  hostDisconnected() {
    this.reset();
  }

  reset() {
    this.attempt = {};
    this.busy = false;
    this.error = null;
  }

  fail(message: string, code?: string) {
    this.error = code === undefined ? { message } : { message, code };
    this.host.requestUpdate();
  }

  async run<T>(send: () => Promise<Changed<T>>, completed: (value: T) => void) {
    if (this.busy) return;
    const attempt = this.attempt;
    const session = runtimeFor(this.host.ownerDocument).session;
    const current = () =>
      this.host.isConnected && attempt === this.attempt && session === runtimeFor(this.host.ownerDocument).session;
    this.busy = true;
    this.error = null;
    this.host.requestUpdate();
    try {
      const result = await send();
      if (!current()) return;
      if (result.ok) completed(result.value);
      else this.fail(result.error, result.code);
    } catch (error) {
      if (current() && !(error instanceof RuntimeError || error instanceof SignedOut)) {
        this.fail("The change could not be saved. Try again.");
      }
    } finally {
      if (current()) {
        this.busy = false;
        this.host.requestUpdate();
      }
    }
  }
}
