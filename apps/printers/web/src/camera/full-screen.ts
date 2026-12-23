export async function requestNative(node: Pick<HTMLElement, "requestFullscreen">) {
  try {
    await node.requestFullscreen();
    return true;
  } catch {
    // An exposed API can still refuse fullscreen inside an embed.
    return false;
  }
}

type ViewportSurface = Pick<HTMLElement, "setAttribute" | "removeAttribute"> &
  Partial<Pick<HTMLElement, "showPopover">>;

export function showInViewport(node: ViewportSurface) {
  node.setAttribute("data-camera-fullscreen", "");
  // Top-layer placement also works inside a card that establishes a containing block.
  if (typeof node.showPopover === "function") {
    node.setAttribute("popover", "manual");
    try {
      node.showPopover();
    } catch {
      node.removeAttribute("popover");
    }
  }
  return () => {
    node.removeAttribute("popover");
    node.removeAttribute("data-camera-fullscreen");
  };
}

const viewportLocks = new WeakMap<Document, { count: number; restore: () => void }>();

function lockViewport(document: Document) {
  const style = document.documentElement.style;
  const overflow = style.getPropertyValue("overflow");
  const priority = style.getPropertyPriority("overflow");
  const lock = viewportLocks.get(document) ?? {
    count: 0,
    restore: () => style.setProperty("overflow", overflow, priority),
  };
  if (lock.count++ === 0) {
    viewportLocks.set(document, lock);
    style.setProperty("overflow", "hidden");
  }
  return () => {
    if (--lock.count === 0) {
      viewportLocks.delete(document);
      lock.restore();
    }
  };
}

interface NativeScreen {
  current(document: Document): Element | null;
  supports(document: Document): boolean;
  request(node: HTMLElement): Promise<boolean>;
  exit(document: Document): Promise<void>;
}

const browserScreen: NativeScreen = {
  current: (document) => document.fullscreenElement,
  supports: (document) =>
    typeof HTMLElement.prototype.requestFullscreen === "function" && document.fullscreenEnabled !== false,
  request: requestNative,
  exit: (document) => document.exitFullscreen(),
};

export class CameraScreen {
  private target: HTMLElement | undefined;
  private fallback: (() => void) | undefined;
  private opener: HTMLElement | undefined;
  private sequence = 0;
  private native = false;

  constructor(
    private readonly changed: () => void,
    private readonly api = browserScreen,
  ) {}

  get full() {
    return this.native || this.fallback !== undefined;
  }

  supportsNative(document: Document) {
    return this.api.supports(document);
  }

  private nativeChanged = () => {
    const target = this.target;
    const next = target !== undefined && this.api.current(target.ownerDocument) === target;
    if (next === this.native) return;
    this.native = next;
    if (!next) this.restoreFocus();
    this.changed();
  };

  private escape = (event: KeyboardEvent) => {
    if (event.key !== "Escape" || event.defaultPrevented) return;
    event.preventDefault();
    this.closeFallback();
  };

  attach(target: HTMLElement | undefined) {
    if (this.target === target) return;
    this.detach();
    this.target = target;
    target?.ownerDocument.addEventListener("fullscreenchange", this.nativeChanged);
  }

  detach() {
    this.sequence++;
    const target = this.target;
    this.opener = undefined;
    if (!target) return;
    this.closeFallback();
    target.ownerDocument.removeEventListener("fullscreenchange", this.nativeChanged);
    this.target = undefined;
    this.native = false;
    if (this.api.current(target.ownerDocument) === target) void this.exit(target.ownerDocument);
  }

  async toggle(opener: EventTarget | null, allowFallback: boolean) {
    const target = this.target;
    if (!target) return;
    if (this.fallback) {
      this.closeFallback();
      return;
    }
    const { ownerDocument: document } = target;
    if (this.api.current(document) === target) {
      await this.exit(document);
      return;
    }
    this.opener = opener instanceof HTMLElement ? opener : undefined;
    const attempt = ++this.sequence;
    if (this.supportsNative(document) && (await this.api.request(target))) {
      if (target !== this.target && this.api.current(document) === target) await this.exit(document);
      return;
    }
    if (!allowFallback || !target.isConnected || attempt !== this.sequence) return;
    const hide = showInViewport(target);
    const unlock = lockViewport(document);
    this.fallback = () => {
      hide();
      unlock();
    };
    document.addEventListener("keydown", this.escape);
    this.restoreFocus(false);
    this.changed();
  }

  private async exit(document: Document) {
    try {
      await this.api.exit(document);
    } catch {
      // Fullscreen may already have closed through the browser's own controls.
    }
  }

  private closeFallback() {
    if (!this.fallback) return;
    this.target?.ownerDocument.removeEventListener("keydown", this.escape);
    this.fallback();
    this.fallback = undefined;
    this.restoreFocus();
    this.changed();
  }

  private restoreFocus(clear = true) {
    this.opener?.focus({ preventScroll: true });
    if (clear) this.opener = undefined;
  }
}
