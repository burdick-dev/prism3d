import { type BrowserRuntime, runtimeFor } from "@prism3d/shared/runtime";
import { watchCameraSession } from "../../camera/playback";
import type { PrusaPrinter, PrusaTarget } from "../../fleet-data/prusa-fleet";

export type Mode = "details" | "snapshot" | "edit" | "remove";

export function targetOf({ id, account_id, revision }: PrusaPrinter): PrusaTarget {
  return { id, account_id, revision };
}

function identity({ id, account_id, revision }: PrusaTarget) {
  return JSON.stringify([id, account_id, revision]);
}

interface Lease {
  readonly identity: string;
  readonly mode: Mode;
  readonly controller: AbortController;
}

// A successful opt-out or removal must revoke a sibling still before the re-read finishes.
// Notices stay inside this publication, in the owning document, with no retained data.
const notices = new WeakMap<Document, EventTarget>();

export class BorrowedBinding {
  private listeners: AbortController | undefined;
  private stopSession: (() => void) | undefined;
  private lease: Lease | undefined;
  private blocked: PrusaPrinter | undefined;
  private localNotices: EventTarget | undefined;

  constructor(
    private readonly host: HTMLElement,
    private readonly source: () => PrusaPrinter | undefined,
    private readonly mode: () => Mode,
    private readonly reset: () => void,
  ) {}

  connect() {
    const runtime = runtimeFor(this.host.ownerDocument);
    const document = this.host.ownerDocument;
    const listeners = new AbortController();
    this.listeners = listeners;
    const options = { signal: listeners.signal };
    this.stopSession = watchCameraSession(runtime, this.block);
    document.defaultView?.addEventListener("pagehide", this.block, options);
    document.addEventListener("visibilitychange", this.hide, options);
    let local = notices.get(document);
    if (!local) {
      local = new EventTarget();
      notices.set(document, local);
    }
    this.localNotices = local;
    local.addEventListener("revoke", this.revoke, options);
    return runtime;
  }

  disconnect() {
    this.listeners?.abort();
    this.listeners = undefined;
    this.stopSession?.();
    this.stopSession = undefined;
    this.localNotices = undefined;
    this.release();
    this.blocked = undefined;
  }

  sync(runtime: BrowserRuntime): PrusaPrinter | undefined {
    const source = this.visible(runtime);
    const mode = this.mode();
    if (!source) {
      if (this.lease) this.release();
    } else if (!this.lease || this.lease.identity !== identity(source) || this.lease.mode !== mode) {
      this.release();
      this.lease = { identity: identity(source), mode, controller: new AbortController() };
    }
    return source;
  }

  signal(runtime: BrowserRuntime): AbortSignal | undefined {
    const source = this.visible(runtime);
    const lease = this.lease;
    return source && lease?.identity === identity(source) && lease.mode === this.mode()
      ? lease.controller.signal
      : undefined;
  }

  revokePhotos(target: PrusaTarget) {
    this.localNotices?.dispatchEvent(new CustomEvent("revoke", { detail: identity(target) }));
  }

  private visible(runtime: BrowserRuntime) {
    const source = this.source();
    if (
      !source ||
      source === this.blocked ||
      !this.host.isConnected ||
      this.host.ownerDocument.hidden ||
      !runtime.session ||
      runtime.session.access.role === "guest"
    )
      return undefined;
    return this.mode() === "snapshot" && source.cloud_snapshots !== true ? undefined : source;
  }

  private hide = () => {
    if (this.host.ownerDocument.hidden) this.block();
  };

  private block = () => {
    this.blocked = this.source();
    this.release();
  };

  private revoke = (event: Event) => {
    if (this.mode() !== "snapshot" || !(event instanceof CustomEvent)) return;
    if (this.lease?.identity === event.detail) this.block();
  };

  private release() {
    this.lease?.controller.abort();
    this.lease = undefined;
    this.reset();
  }
}
