import "./full-screen.css";
import { type RefObject, useEffect, useState } from "react";

export async function requestNative(node: Pick<HTMLElement, "requestFullscreen">) {
  try {
    await node.requestFullscreen();
    return true;
  } catch {
    // A browser can expose the API without allowing this request.
    return false;
  }
}

type ViewportSurface = Pick<HTMLElement, "setAttribute" | "removeAttribute"> &
  Partial<Pick<HTMLElement, "showPopover">>;

export function showInViewport(node: ViewportSurface) {
  node.setAttribute("data-camera-fullscreen", "");
  // A top-layer popover also works inside cards that establish a CSS containing block.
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

/** Use the browser fullscreen API, or fill the viewport in place without moving/restarting the media. */
export function useFullScreen(target: RefObject<HTMLElement | null>, { fallback = true } = {}) {
  const [native, setNative] = useState(false);
  const [expanded, setExpanded] = useState<HTMLElement | null>(null);
  const supportsNative =
    typeof HTMLElement.prototype.requestFullscreen === "function" && document.fullscreenEnabled !== false;

  useEffect(() => {
    const changed = () => setNative(target.current !== null && document.fullscreenElement === target.current);
    document.addEventListener("fullscreenchange", changed);
    return () => document.removeEventListener("fullscreenchange", changed);
  }, [target]);

  useEffect(() => {
    if (!expanded) return;
    const hide = showInViewport(expanded);
    const leaveOnEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented) return;
      event.preventDefault();
      setExpanded(null);
    };
    document.addEventListener("keydown", leaveOnEscape);
    return () => {
      document.removeEventListener("keydown", leaveOnEscape);
      hide();
    };
  }, [expanded]);

  async function toggle() {
    const node = target.current;
    if (!node) return;
    if (expanded) return setExpanded(null);
    if (document.fullscreenElement === node) return document.exitFullscreen().catch(() => {});
    if (supportsNative && (await requestNative(node))) return;
    if (fallback && node.isConnected) setExpanded(node);
  }

  return { full: native || expanded !== null, canFill: supportsNative || fallback, toggle };
}
